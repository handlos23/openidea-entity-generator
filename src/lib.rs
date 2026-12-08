//! Entity Generator for OpenIDEA.
//!
//! Parses a `CREATE TABLE` statement and produces a Java entity class, either
//! plain (with getters/setters) or Lombok (`@Data`). The DDL can be pasted into
//! the view or loaded from the focused SQL editor. Generation is pure local
//! computation — no network access and no database connection.

mod ddl;

use openidea_plugin::host::{self, storage};
use openidea_plugin::views::{Body, View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, LogLevel, Plugin, register_plugin};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use ddl::{Style, generate_entity, parse_table};

const VIEW: &str = "entity-generator";
const DRAFT_KEY: &str = "draft.v1";
const PAGE: &str = include_str!("page.html");
const MAX_DDL_BYTES: usize = 512 * 1024;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Draft {
    #[serde(default)]
    ddl: String,
    #[serde(default)]
    output: String,
    #[serde(default)]
    package: String,
    #[serde(default)]
    class_name: String,
    #[serde(default = "default_style")]
    style: String,
}

fn default_style() -> String {
    "plain".to_owned()
}

fn operation_log(message: &str) {
    host::log(LogLevel::Info, &format!("entity-generator {message}"));
}

fn post(message: &Value) -> Result<(), Error> {
    host::post_view_message(VIEW, &message.to_string())
}

fn post_error(message: &str) {
    let _ = post(&json!({ "op": "error", "error": message }));
}

fn load_draft() -> Draft {
    let Some(raw) = storage::get(DRAFT_KEY).ok().flatten() else {
        return Draft::default();
    };
    serde_json::from_str(&raw).unwrap_or_else(|_| Draft {
        style: default_style(),
        ..Draft::default()
    })
}

fn save_draft(draft: &Draft) -> Result<(), Error> {
    let raw = serde_json::to_string(draft).map_err(|e| Error::Failed(e.to_string()))?;
    storage::set(DRAFT_KEY, &raw)
}

fn post_state(draft: &Draft) -> Result<(), Error> {
    post(&json!({
        "op": "state",
        "ddl": draft.ddl,
        "output": draft.output,
        "package": draft.package,
        "className": draft.class_name,
        "style": draft.style
    }))
}

fn generate(text: &str, style: &str, package: &str) -> Result<(String, String), Error> {
    if text.trim().is_empty() {
        return Err(Error::Invalid("DDL 不能为空 / DDL is empty".into()));
    }
    if text.len() > MAX_DDL_BYTES {
        return Err(Error::Failed(format!(
            "DDL 超过 {MAX_DDL_BYTES} 字节限制 / DDL exceeds {MAX_DDL_BYTES} bytes"
        )));
    }
    let table = parse_table(text).ok_or_else(|| {
        Error::Invalid(
            "未找到有效的 CREATE TABLE 语句 / No valid CREATE TABLE statement found".into(),
        )
    })?;
    let out = generate_entity(&table, Style::parse(style), package);
    if out.len() > MAX_OUTPUT_BYTES {
        return Err(Error::Failed(
            "生成结果过大 / Generated entity is too large".into(),
        ));
    }
    Ok((out, table.class_name))
}

fn sanitize_file_name(name: &str, fallback: &str) -> String {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let safe: String = basename
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    let safe = safe.trim_matches('.').to_owned();
    if safe.is_empty() {
        fallback.to_owned()
    } else {
        safe
    }
}

fn entity_path(package: &str, file_name: &str) -> String {
    let mut segments: Vec<String> = vec!["src".to_owned(), "main".to_owned(), "java".to_owned()];
    for part in package.split('.') {
        if !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            segments.push(part.to_owned());
        }
    }
    segments.push(file_name.to_owned());
    segments.join("/")
}

fn handle_message(text: &str, ctx: &Invocation) -> Result<(), Error> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| Error::Invalid("页面消息格式不正确 / Invalid view message".into()))?;
    let op = value.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "init" => {
            let draft = load_draft();
            post_state(&draft)
        }
        "load-editor" => {
            let editor = ctx.editor().ok_or_else(|| {
                Error::Invalid("请先打开一个编辑器 / Open an editor first".into())
            })?;
            let doc = editor.document()?;
            if doc.text.is_empty() {
                return Err(Error::Invalid("编辑器为空 / Editor is empty".into()));
            }
            post(&json!({ "op": "loaded", "ddl": doc.text }))
        }
        "generate" => {
            let ddl = value.get("ddl").and_then(Value::as_str).unwrap_or("");
            let style = value
                .get("style")
                .and_then(Value::as_str)
                .unwrap_or("plain");
            let package = value.get("package").and_then(Value::as_str).unwrap_or("");
            let (out, class_name) = generate(ddl, style, package)?;
            let file_name = format!("{class_name}.java");
            let mut draft = load_draft();
            draft.ddl = ddl.to_owned();
            draft.output = out.clone();
            draft.package = package.to_owned();
            draft.class_name = class_name.clone();
            draft.style = style.to_owned();
            save_draft(&draft)?;
            post(
                &json!({ "op": "generated", "output": out, "className": class_name, "fileName": file_name }),
            )
        }
        "save" => {
            let content = value.get("content").and_then(Value::as_str).unwrap_or("");
            if content.trim().is_empty() {
                return Err(Error::Invalid("没有可保存的内容 / Nothing to save".into()));
            }
            if content.len() > MAX_OUTPUT_BYTES {
                return Err(Error::Failed("内容过大 / Content is too large".into()));
            }
            let package = value.get("package").and_then(Value::as_str).unwrap_or("");
            let file_name = value
                .get("fileName")
                .and_then(Value::as_str)
                .unwrap_or("Entity.java");
            let file_name = sanitize_file_name(file_name, "Entity.java");
            let path = entity_path(package, &file_name);
            let project = ctx
                .project()
                .ok_or_else(|| Error::Invalid("没有打开的项目 / No project is open".into()))?;
            if project.exists(&path).unwrap_or(false) {
                return Err(Error::Invalid(format!(
                    "文件已存在，未覆盖 / File already exists, not overwritten: {path}"
                )));
            }
            project.write_file(&path, content)?;
            post(&json!({ "op": "saved", "path": path }))
        }
        "copy" => {
            let text = value.get("text").and_then(Value::as_str).unwrap_or("");
            if text.is_empty() {
                return Err(Error::Invalid("没有可复制的内容 / Nothing to copy".into()));
            }
            if text.len() > MAX_OUTPUT_BYTES {
                return Err(Error::Failed("内容过大 / Content is too large".into()));
            }
            host::copy_to_clipboard(text)?;
            post(&json!({ "op": "copied" }))
        }
        _ => Err(Error::Invalid(format!(
            "未知操作 / Unknown operation: {op}"
        ))),
    }
}

#[derive(Default)]
struct EntityGenerator;

impl Plugin for EntityGenerator {
    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        match id {
            "open" => {
                host::reveal_view(VIEW)?;
                post_state(&load_draft())?;
                Ok(None)
            }
            "generate" => {
                // When invoked from a command, take the DDL from the focused editor.
                let editor = ctx.editor().ok_or_else(|| {
                    Error::Invalid("请先打开一个包含 CREATE TABLE 的文件 / Open a file with CREATE TABLE first".into())
                })?;
                let doc = editor.document()?;
                let (out, class_name) = generate(&doc.text, "plain", "")?;
                let mut draft = load_draft();
                draft.ddl = doc.text;
                draft.output = out.clone();
                draft.class_name = class_name.clone();
                save_draft(&draft)?;
                host::reveal_view(VIEW)?;
                post(
                    &json!({ "op": "generated", "output": out, "className": class_name, "fileName": format!("{class_name}.java") }),
                )?;
                Ok(Some(class_name))
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }
}

impl Views for EntityGenerator {
    fn render(
        &mut self,
        view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        Ok(View::new(Body::Html(PAGE.into())))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        if let ViewEvent::Message(text) = event {
            let op = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("op").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "invalid_json".into());
            operation_log(&format!("request op={op}"));
            if let Err(error) = handle_message(&text, ctx) {
                post_error(&error.to_string());
            }
        }
        Ok(())
    }
}

register_plugin!(EntityGenerator, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    fn ddl() -> &'static str {
        "CREATE TABLE `user` (`id` BIGINT NOT NULL, `user_name` VARCHAR(64), PRIMARY KEY (`id`));"
    }

    #[test]
    fn entity_path_uses_src_main_java() {
        assert_eq!(
            entity_path("com.example", "User.java"),
            "src/main/java/com/example/User.java"
        );
    }

    #[test]
    fn sanitize_file_name_blocks_traversal() {
        assert_eq!(
            sanitize_file_name("../evil.java", "Entity.java"),
            "evil.java"
        );
        assert_eq!(sanitize_file_name("..", "Entity.java"), "Entity.java");
    }

    #[test]
    fn generate_produces_plain_entity() {
        let (out, name) = generate(ddl(), "plain", "com.example").unwrap();
        assert_eq!(name, "User");
        assert!(out.contains("package com.example;"));
        assert!(out.contains("public class User"));
        assert!(out.contains("private Long id;"));
        assert!(out.contains("getUserName()"));
    }

    #[test]
    fn generate_produces_lombok_entity() {
        let (out, _) = generate(ddl(), "lombok", "").unwrap();
        assert!(out.contains("import lombok.Data;"));
        assert!(out.contains("@Data"));
        assert!(!out.contains("getUserName()"));
    }

    #[test]
    fn generate_rejects_empty_and_invalid_ddl() {
        assert!(generate("", "plain", "").is_err());
        assert!(generate("SELECT 1", "plain", "").is_err());
    }

    #[test]
    fn generate_view_accepts_ddl_with_escaped_quote_in_comment() {
        // Entry-point regression for the review defect: the public view
        // handler previously returned "No valid CREATE TABLE statement found".
        let host = MockHost::install().with_capabilities(&["storage"]);
        let ddl = r"CREATE TABLE users (id BIGINT COMMENT 'user\'s identifier', name VARCHAR(64));";
        let mut plugin = EntityGenerator;
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(
                    json!({"op":"generate","ddl":ddl,"style":"plain","package":""}).to_string(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let raw = host.view_messages().pop().unwrap().1;
        let reply: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(reply["op"], "generated", "{raw}");
        assert_eq!(reply["className"], "Users", "{raw}");
        let output = reply["output"].as_str().unwrap();
        assert!(output.contains("private Long id;"), "{output}");
        assert!(output.contains("private String name;"), "{output}");
        assert!(!raw.contains("No valid CREATE TABLE"), "{raw}");
    }

    #[test]
    fn load_editor_posts_ddl_to_view() {
        let host = MockHost::install().with_capabilities(&["editor.read"]);
        host.open_editor("/p/schema.sql", "sql", ddl(), &[]);
        let mut plugin = EntityGenerator;
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(json!({"op":"load-editor"}).to_string()),
                &host.invocation(),
            )
            .unwrap();
        let reply: Value = serde_json::from_str(&host.view_messages().pop().unwrap().1).unwrap();
        assert_eq!(reply["op"], "loaded");
        assert!(reply["ddl"].as_str().unwrap().contains("CREATE TABLE"));
    }

    #[test]
    fn copy_routes_through_host_clipboard() {
        let host = MockHost::install().with_capabilities(&["clipboard"]);
        let mut plugin = EntityGenerator;
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(json!({"op":"copy","text":"class User {}"}).to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert_eq!(host.clipboard().as_deref(), Some("class User {}"));
    }

    #[test]
    fn copy_rejects_empty_without_touching_clipboard() {
        let host = MockHost::install().with_capabilities(&["clipboard"]);
        let mut plugin = EntityGenerator;
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(json!({"op":"copy","text":""}).to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!(host.clipboard().is_none());
        let raw = host.view_messages().pop().unwrap().1;
        assert!(raw.contains("\"op\":\"error\""), "{raw}");
    }

    #[test]
    fn save_writes_project_file() {
        let host = MockHost::install().with_capabilities(&["project.read", "project.write"]);
        host.add_project("/proj");
        let mut plugin = EntityGenerator;
        plugin.handle(
            VIEW,
            ViewEvent::Message(json!({"op":"save","content":"class User {}","package":"com.example","fileName":"User.java"}).to_string()),
            &host.invocation(),
        ).unwrap();
        let reply: Value = serde_json::from_str(&host.view_messages().pop().unwrap().1).unwrap();
        assert_eq!(reply["op"], "saved");
        assert_eq!(reply["path"], "src/main/java/com/example/User.java");
    }
}
