# template

用于快速启动一个项目的模板，目前包含了以下自己实现的库：

- lib-json: 一个 json 解析库，支持将字符串解析为 json 对象。
- lib-sql：一个 sql 关系映射库，支持将默认常见的数据库增删查改，同时封装了返回对象。

## 构建

```
cargo build --release --target x86_64-unknown-linux-musl
```