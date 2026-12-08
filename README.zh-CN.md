# Entity Generator for OpenIDEA

在 OpenIDEA 中把 `CREATE TABLE` 语句转换为 Java 实体类，全程本地完成——不连接数据库、不访问网络。

## 功能

- **灵活输入**：在工具窗口粘贴 DDL，或从当前编辑器加载
- **两种风格**：带 getter/setter 的普通 Java 类，或简洁的 Lombok `@Data` 类
- **类型映射**：BIGINT → Long、DECIMAL → BigDecimal、DATETIME/TIMESTAMP → LocalDateTime、JSON → String、BLOB → byte[] 等
- **元数据**：列注释转为 Javadoc，识别主键和 NOT NULL 列
- **复制或保存**：复制到剪贴板，或保存到 `src/main/java/<包名>/<类名>.java`
- **不覆盖**：目标文件已存在时报错，不会替换
- **中英界面**：一个窗口内切换英文和中文

## 使用

1. 打开 **Entity Generator** 工具窗口（Tools 菜单）。
2. 粘贴 `CREATE TABLE` 语句，或在 `.sql` 文件为当前编辑器时点击「从编辑器加载」。
3. 选择风格（普通 / Lombok），填写包名，点击「生成」。
4. 检查生成的类，然后「复制」或「保存到项目」。

支持常见的 MySQL 和 PostgreSQL DDL 形式（`CREATE TABLE [IF NOT EXISTS] [schema.]name (...)`）。

## 权限

在 `plugin.toml` 中声明：

- `storage` — 在 IDE 重启之间保留上次的 DDL 和生成的类
- `editor.read` — 从当前编辑器加载 DDL
- `project.read` / `project.write` — 检查并创建项目中的实体文件
- `clipboard` — 复制生成的类

不申请网络权限，插件不连接数据库。

## 构建

```bash
openidea-plugin build .
openidea-plugin pack . --key <私钥> --publisher handlos23 \
  --out dist/handlos23.entity-generator-0.1.0.oiplugin
openidea-plugin check dist/handlos23.entity-generator-0.1.0.oiplugin
```

完整发布流程见 [docs/PUBLISHING.md](docs/PUBLISHING.md)。

## 许可证

MIT
