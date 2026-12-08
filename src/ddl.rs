//! Conservative `CREATE TABLE` scanning and Java entity generation.
//!
//! The parser handles the common MySQL/PostgreSQL column shapes found in
//! DDL exported by database tools. It is intentionally not a full SQL parser:
//! constructs it does not understand are skipped rather than guessed.

use std::collections::BTreeSet;

/// A parsed column definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub sql_name: String,
    pub field_name: String,
    pub java_type: String,
    pub comment: String,
    pub primary_key: bool,
    pub nullable: bool,
}

/// A parsed table definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub sql_name: String,
    pub class_name: String,
    pub comment: String,
    pub columns: Vec<Column>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Plain,
    Lombok,
}

impl Style {
    pub fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("lombok") {
            Style::Lombok
        } else {
            Style::Plain
        }
    }
}

fn strip_sql_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                out.push(chars[i]);
            } else if c == '\'' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '\'' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '-' && i + 2 < chars.len() && chars[i + 1] == '-' && chars[i + 2].is_whitespace() {
            i += 3;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn unquote(identifier: &str) -> String {
    let trimmed = identifier.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'`' && bytes[bytes.len() - 1] == b'`')
            || (bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'[' && bytes[bytes.len() - 1] == b']'))
    {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}

/// Convert a SQL identifier to lowerCamelCase.
pub fn to_camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in name.chars() {
        if c == '_' || c == '-' || c == ' ' {
            upper = true;
        } else if upper {
            for u in c.to_uppercase() {
                out.push(u);
            }
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// Convert a SQL identifier to UpperCamelCase for a class name.
pub fn to_pascal(name: &str) -> String {
    let camel = to_camel(name);
    let mut chars = camel.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Map a SQL type to a Java type. Unknown types fall back to `String`.
pub fn map_type(sql_type: &str) -> String {
    let base = sql_type
        .split(|c: char| c == '(' || c.is_whitespace())
        .next()
        .unwrap_or(sql_type)
        .trim()
        .trim_end_matches(',')
        .to_ascii_uppercase();
    match base.as_str() {
        "TINYINT" => "Byte".to_owned(),
        "SMALLINT" | "INT2" => "Short".to_owned(),
        "INT" | "INTEGER" | "INT4" | "MEDIUMINT" => "Integer".to_owned(),
        "BIGINT" | "INT8" => "Long".to_owned(),
        "FLOAT" | "FLOAT4" | "REAL" => "Float".to_owned(),
        "DOUBLE" | "FLOAT8" => "Double".to_owned(),
        "DECIMAL" | "NUMERIC" => "BigDecimal".to_owned(),
        "BOOLEAN" | "BOOL" => "Boolean".to_owned(),
        "BIT" => "Boolean".to_owned(),
        "DATE" => "LocalDate".to_owned(),
        "TIME" => "LocalTime".to_owned(),
        "DATETIME" | "TIMESTAMP" | "TIMESTAMPTZ" => "LocalDateTime".to_owned(),
        "BLOB" | "BINARY" | "VARBINARY" | "BYTEA" => "byte[]".to_owned(),
        "JSON" | "JSONB" => "String".to_owned(),
        _ => "String".to_owned(),
    }
}

/// Split on a delimiter that is not inside quotes or parentheses.
fn split_top_level(input: &str, delimiter: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut paren = 0i32;
    let mut quote = false;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if quote {
            if c == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if c == '\'' {
                quote = false;
            }
        } else if c == '\'' {
            quote = true;
        } else if c == '(' {
            paren += 1;
        } else if c == ')' {
            paren -= 1;
        } else if c == delimiter && paren == 0 {
            let part: String = chars[start..i].iter().collect();
            parts.push(part);
            start = i + 1;
        }
        i += 1;
    }
    let part: String = chars[start..].iter().collect();
    parts.push(part);
    parts
}

fn find_matching_paren(source: &str, open: usize) -> Option<usize> {
    let chars: Vec<char> = source.chars().collect();
    let mut depth = 0i32;
    let mut quote = false;
    let mut i = open;
    while i < chars.len() {
        let c = chars[i];
        if quote {
            // Mirror strip_sql_comments / split_top_level: a backslash inside
            // a string escapes the following character, so an escaped quote
            // (`user\'s`) must not close the string early.
            if c == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if c == '\'' {
                quote = false;
            }
            i += 1;
            continue;
        }
        match c {
            '\'' => quote = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    // Convert char index to byte index.
                    return source.char_indices().nth(i).map(|(b, _)| b);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Parse the first `CREATE TABLE` statement found in `source`.
pub fn parse_table(source: &str) -> Option<Table> {
    let clean = strip_sql_comments(source);
    let upper = clean.to_ascii_uppercase();
    let create = upper.find("CREATE TABLE")?;
    let header_start = create + "CREATE TABLE".len();

    // Locate the opening parenthesis of the column list in the original text.
    // `upper` is ASCII-only and byte-for-byte the same length as `clean`
    // (to_ascii_uppercase never changes UTF-8 byte lengths), so indices map
    // directly between them.
    let open_abs = header_start + upper[header_start..].find('(')?;
    let header = &clean[header_start..open_abs];
    let header_upper = &upper[header_start..open_abs];
    // Skip optional IF NOT EXISTS, then take the last identifier before '(',
    // which handles both `table` and `schema.table` forms.
    let name_part = if let Some(pos) = header_upper.find("IF NOT EXISTS") {
        &header[pos + "IF NOT EXISTS".len()..]
    } else {
        header
    };
    let sql_name = unquote(
        name_part
            .split(|c: char| c.is_whitespace() || c == '.')
            .rev()
            .find(|s| !s.is_empty())?,
    );
    if sql_name.is_empty() {
        return None;
    }
    let close_abs = find_matching_paren(&clean, open_abs)?;
    let body = &clean[open_abs + 1..close_abs];

    let mut columns: Vec<Column> = Vec::new();
    let mut primary_keys: BTreeSet<String> = BTreeSet::new();
    for raw in split_top_level(body, ',') {
        let item = raw.trim().trim_start_matches('(').trim();
        if item.is_empty() {
            continue;
        }
        let item_upper = item.to_ascii_uppercase();
        if item_upper.starts_with("PRIMARY KEY") {
            if let Some(open2) = item.find('(')
                && let Some(close2) = item.rfind(')')
            {
                for key in item[open2 + 1..close2].split(',') {
                    let k = unquote(key);
                    if !k.is_empty() {
                        primary_keys.insert(k.to_ascii_lowercase());
                    }
                }
            }
            continue;
        }
        if item_upper.starts_with("KEY ")
            || item_upper.starts_with("INDEX ")
            || item_upper.starts_with("UNIQUE ")
            || item_upper.starts_with("CONSTRAINT ")
            || item_upper.starts_with("FOREIGN KEY")
        {
            continue;
        }
        let first_token_end = item.find(|c: char| c.is_whitespace()).unwrap_or(item.len());
        let sql_name = unquote(&item[..first_token_end]);
        if sql_name.is_empty() {
            continue;
        }
        let rest = &item[first_token_end..];
        let type_name = rest
            .trim_start()
            .split(|c: char| c.is_whitespace() || c == ',')
            .next()
            .unwrap_or("");
        if type_name.is_empty() {
            continue;
        }
        let java_type = map_type(type_name);
        let nullable = !rest.to_ascii_uppercase().contains("NOT NULL");
        let inline_pk = rest.to_ascii_uppercase().contains("PRIMARY KEY");
        if inline_pk {
            primary_keys.insert(sql_name.to_ascii_lowercase());
        }
        let comment = extract_comment(rest);
        columns.push(Column {
            field_name: to_camel(&sql_name),
            sql_name,
            java_type,
            comment,
            primary_key: false,
            nullable,
        });
    }
    for column in &mut columns {
        column.primary_key = primary_keys.contains(&column.sql_name.to_ascii_lowercase());
    }
    if columns.is_empty() {
        return None;
    }
    let comment = extract_table_comment(&clean[close_abs..]);
    Some(Table {
        class_name: to_pascal(&sql_name),
        sql_name,
        comment,
        columns,
    })
}

fn extract_comment(definition: &str) -> String {
    let upper = definition.to_ascii_uppercase();
    let Some(pos) = upper.find("COMMENT") else {
        return String::new();
    };
    let rest = &definition[pos + "COMMENT".len()..];
    let rest = rest.trim_start().trim_start_matches('=').trim_start();
    if !rest.starts_with('\'') {
        return String::new();
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\'' {
            break;
        }
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_owned()
}

fn extract_table_comment(tail: &str) -> String {
    extract_comment(tail)
}

fn needs_imports(columns: &[Column]) -> Vec<&'static str> {
    let mut set = BTreeSet::new();
    for column in columns {
        match column.java_type.as_str() {
            "BigDecimal" => {
                set.insert("java.math.BigDecimal");
            }
            "LocalDate" => {
                set.insert("java.time.LocalDate");
            }
            "LocalTime" => {
                set.insert("java.time.LocalTime");
            }
            "LocalDateTime" => {
                set.insert("java.time.LocalDateTime");
            }
            _ => {}
        }
    }
    set.into_iter().collect()
}

/// Generate a Java entity class for a parsed table.
pub fn generate_entity(table: &Table, style: Style, package: &str) -> String {
    let mut out = String::new();
    if !package.is_empty() {
        out.push_str(&format!("package {};\n\n", package.trim()));
    }
    let imports = needs_imports(&table.columns);
    if style == Style::Lombok {
        out.push_str("import lombok.Data;\n");
    }
    for import in &imports {
        out.push_str(&format!("import {};\n", import));
    }
    if !imports.is_empty() || style == Style::Lombok {
        out.push('\n');
    }
    if style == Style::Lombok {
        out.push_str("@Data\n");
    }
    if !table.comment.is_empty() {
        out.push_str(&format!("/** {} */\n", table.comment.replace('\n', " ")));
    }
    out.push_str(&format!("public class {} {{\n", table.class_name));
    for column in &table.columns {
        if !column.comment.is_empty() {
            out.push_str(&format!(
                "    /** {} */\n",
                column.comment.replace('\n', " ")
            ));
        }
        out.push_str(&format!(
            "    private {} {};\n",
            column.java_type, column.field_name
        ));
    }
    if style == Style::Plain {
        for column in &table.columns {
            let cap = to_pascal(&column.field_name);
            let getter = if column.java_type == "Boolean" {
                format!("is{}", cap)
            } else {
                format!("get{}", cap)
            };
            out.push_str(&format!(
                "\n    public {} {}() {{\n        return {};\n    }}\n",
                column.java_type, getter, column.field_name
            ));
            out.push_str(&format!(
                "\n    public void set{}({} {}) {{\n        this.{} = {};\n    }}\n",
                cap, column.java_type, column.field_name, column.field_name, column.field_name
            ));
        }
    }
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ddl() -> &'static str {
        r#"
CREATE TABLE `sys_user` (
  `id` BIGINT NOT NULL COMMENT '主键' AUTO_INCREMENT,
  `user_name` VARCHAR(64) NOT NULL COMMENT '用户名',
  `age` INT DEFAULT 0,
  `balance` DECIMAL(10,2) DEFAULT NULL,
  `created_at` DATETIME NOT NULL,
  `active` BOOLEAN DEFAULT TRUE,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COMMENT='系统用户表';
"#
    }

    #[test]
    fn parses_table_name_and_comment() {
        let table = parse_table(ddl()).unwrap();
        assert_eq!(table.sql_name, "sys_user");
        assert_eq!(table.class_name, "SysUser");
        assert_eq!(table.comment, "系统用户表");
    }

    #[test]
    fn parses_columns_types_and_primary_key() {
        let table = parse_table(ddl()).unwrap();
        assert_eq!(table.columns.len(), 6);
        assert_eq!(table.columns[0].sql_name, "id");
        assert_eq!(table.columns[0].field_name, "id");
        assert_eq!(table.columns[0].java_type, "Long");
        assert_eq!(table.columns[0].comment, "主键");
        assert!(table.columns[0].primary_key);
        assert_eq!(table.columns[1].field_name, "userName");
        assert_eq!(table.columns[1].java_type, "String");
        assert!(!table.columns[1].nullable);
        assert_eq!(table.columns[3].java_type, "BigDecimal");
        assert_eq!(table.columns[4].java_type, "LocalDateTime");
        assert_eq!(table.columns[5].java_type, "Boolean");
    }

    #[test]
    fn maps_sql_types_to_java() {
        assert_eq!(map_type("varchar(32)"), "String");
        assert_eq!(map_type("BIGINT"), "Long");
        assert_eq!(map_type("decimal(10,2)"), "BigDecimal");
        assert_eq!(map_type("timestamp"), "LocalDateTime");
        assert_eq!(map_type("blob"), "byte[]");
        assert_eq!(map_type("unknown_type"), "String");
    }

    #[test]
    fn camel_case_conversion() {
        assert_eq!(to_camel("user_name"), "userName");
        assert_eq!(to_camel("created-at"), "createdAt");
        assert_eq!(to_pascal("sys_user"), "SysUser");
    }

    #[test]
    fn generates_plain_entity_with_getters_setters() {
        let table = parse_table(ddl()).unwrap();
        let out = generate_entity(&table, Style::Plain, "com.example.entity");
        assert!(out.contains("package com.example.entity;"));
        assert!(out.contains("public class SysUser {"));
        assert!(out.contains("private Long id;"));
        assert!(out.contains("public String getUserName()"));
        assert!(out.contains("public void setUserName(String userName)"));
        assert!(out.contains("public Boolean isActive()"));
        assert!(out.contains("import java.math.BigDecimal;"));
    }

    #[test]
    fn generates_lombok_entity() {
        let table = parse_table(ddl()).unwrap();
        let out = generate_entity(&table, Style::Lombok, "");
        assert!(out.contains("import lombok.Data;"));
        assert!(out.contains("@Data"));
        assert!(!out.contains("getUserName()"));
    }

    #[test]
    fn handles_if_not_exists_and_postgres_quotes() {
        let src = r#"CREATE TABLE IF NOT EXISTS "public"."orders" (
            "id" integer NOT NULL,
            "total_amount" numeric(12,2),
            PRIMARY KEY ("id")
        );"#;
        let table = parse_table(src).unwrap();
        assert_eq!(table.sql_name, "orders");
        assert_eq!(table.class_name, "Orders");
        assert_eq!(table.columns[0].java_type, "Integer");
        assert_eq!(table.columns[1].java_type, "BigDecimal");
    }

    #[test]
    fn strips_sql_comments() {
        let src = "-- a comment\nCREATE TABLE t (id INT); /* trailing */";
        let table = parse_table(src).unwrap();
        assert_eq!(table.sql_name, "t");
        assert_eq!(table.columns.len(), 1);
    }

    #[test]
    fn escaped_quote_in_comment_does_not_close_column_list() {
        // Exact DDL from review: the apostrophe in 'user\'s identifier' is
        // backslash-escaped. find_matching_paren must skip it, otherwise the
        // string closes early and the column list never balances.
        let src = r"CREATE TABLE users (id BIGINT COMMENT 'user\'s identifier', name VARCHAR(64));";
        let table = parse_table(src).unwrap();
        assert_eq!(table.sql_name, "users");
        assert_eq!(table.class_name, "Users");
        assert_eq!(table.columns.len(), 2);
        assert_eq!(table.columns[0].sql_name, "id");
        assert_eq!(table.columns[0].java_type, "Long");
        assert_eq!(table.columns[0].comment, "user's identifier");
        assert_eq!(table.columns[1].sql_name, "name");
        assert_eq!(table.columns[1].java_type, "String");
    }
}
