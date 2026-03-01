# template

用于快速启动一个项目的模板，目前包含了以下自己实现的库：

- lib-json: 一个 json 解析库，支持将字符串解析为 json 对象。
- lib-sql：一个 sql 关系映射库，支持将默认常见的数据库增删查改，同时封装了返回对象。

## 构建

编译命令

```
cargo build --release --target x86_64-unknown-linux-musl
```

在 `target/x86_64-unknown-linux-musl/release` 下找到生成可执行文件。

将可执行文件 copy 到 docker 路径下，然后构建 docker 镜像

```
cd docker
docker build -t billreco-server .
```

将根路径下 `conf/config.toml` 复制到 `docker/conf` 下，运行镜像

```
docker compose up -d
```

# 更新日志

2026-02-28

- 调整月度资产统计逻辑，现在会默认获取过去12个月的数据，而不是当前年份的数据
- 优化账单搜索，目标转账账户也支持查询了