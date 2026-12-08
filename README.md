# Entity Generator for OpenIDEA

Turn a `CREATE TABLE` statement into a Java entity class without leaving the IDE. Generation is pure local computation — no database connection and no network access.

## Features

- **Flexible input**: paste DDL into the tool window, or load it from the focused editor
- **Two styles**: a plain Java class with getters/setters, or a compact Lombok `@Data` class
- **Type mapping**: BIGINT → Long, DECIMAL → BigDecimal, DATETIME/TIMESTAMP → LocalDateTime, JSON → String, BLOB → byte[], and more
- **Metadata**: column comments become Javadoc; primary keys and NOT NULL columns are recognised
- **Copy or save**: copy to clipboard, or write into `src/main/java/<package>/<Class>.java`
- **No overwrites**: an existing target file produces an error instead of being replaced
- **Bilingual UI**: English and Chinese in one window

## Usage

1. Open the **Entity Generator** tool window (Tools menu).
2. Paste a `CREATE TABLE` statement, or click **Load from editor** while a `.sql` file is focused.
3. Choose a style (plain or Lombok), set the package name, and click **Generate**.
4. Review the generated class, then **Copy** it or **Save to project**.

Supports common MySQL and PostgreSQL DDL forms (`CREATE TABLE [IF NOT EXISTS] [schema.]name (...)`).

## Permissions

Declared in `plugin.toml`:

- `storage` — remember the last DDL and generated class between IDE restarts
- `editor.read` — load DDL from the focused editor
- `project.read` / `project.write` — check for and create the entity file in the project
- `clipboard` — copy the generated class

No network permission is requested. The plugin never connects to a database.

## Build

```bash
openidea-plugin build .
openidea-plugin pack . --key <private-key> --publisher handlos23 \
  --out dist/handlos23.entity-generator-0.1.0.oiplugin
openidea-plugin check dist/handlos23.entity-generator-0.1.0.oiplugin
```

See [docs/PUBLISHING.md](docs/PUBLISHING.md) for the full release flow.

## License

MIT
