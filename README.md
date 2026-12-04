# 衰减保护 LRU + Cache Lab

本项目实现一种 Cache 替换策略：在 LRU 的基础上，让命中过的块获得保护，并使保护随时间指数衰减。

另外实现单级 Cache 模拟器 Cache Lab（Rust + GPUI），用于实验运行和可视化算法对比。具体技术报告见 [report/report.md](report/report.md)。

## 算法

在一次复用保护 LRU（命中置保护位，替换时优先淘汰未保护的块）的基础上，把「保护位」换成会衰减的保护量。每次替换时，淘汰分数最大的块：

```
s = a − B · P · e^(−d/T)
```

- `a`：块距上次访问的年龄。
- `P`：保护位，命中时置 1 并重新计时，装入时清零。
- `d`：距上次命中经过的时长。

参数：

- `B`：保护量，默认 30。`B = 0` 时退化为 LRU。
- `T`：衰减时间，默认 20。
- 计时方式：`d` 默认按本组的替换次数计，也可以按全局访问次数计。

## Cache Lab

### 运行

```sh
cargo run --release
```

## Dev

```sh
make check        # fmt、clippy 和 release 测试
make bench        # 百万次访问计时
make experiments  # 输出报告里的实验表格
make report       # 生成报告 PDF
```
