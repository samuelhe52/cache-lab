# Cache Lab

用 Rust 和 GPUI 实现的单级 Cache 替换策略实验器。配置容量、块大小和路数，从空 Cache 开始推演。可以用一种策略逐步查看状态，也可以用相同配置和访存序列对照两种策略。

## 运行

在 macOS 上安装 Rust 和带 Metal Toolchain 的 Xcode，从项目根目录运行。

```sh
cargo run --release
```

1. 从侧栏选择策略和序列来源。将策略 B 设为「单策略」可关闭对照。
2. 点击「运行」。工作区停在第 0 步，显示初始 Cache 和整条序列的最终统计。
3. 点击序列中的地址、输入步号或使用导航按钮。对照模式还可跳到首次淘汰分歧及上一处、下一处命中差异。
4. 修改配置、序列或策略后，工作区标记「结果已过期」。重新点击「运行」后从第 0 步开始新的推演。

「A1 复用保护」和「A2 保护的代价」会填入短序列。「B7 热点加扫描」和「B8 阶段切换」会填入生成参数。使用长序列时，可以用命中率曲线跳转。曲线默认每 1000 步统计一次，短阶段切换示例适合把窗口调小。

手动输入接受十进制和 `0x` 十六进制地址，最多 10,000 个。文件一行一个地址，忽略空行和以 `#` 开头的行。生成和导入最多 1,000,000 次访问。生成器的「生成预览」会显示摘要与前 200 个地址，也可导出成同样的文本格式。

## SAP-LRU 实验

选择 Stochastic LRU、Aging Protected LRU 或 SAP-LRU 后，侧栏显示适用的温度、衰减时间、保护强度和时钟选项。两列使用相同实验参数。见 [SAP-LRU 实验记录](experiments/sap-lru.md)中的合成负载对照、真实轨迹结果和复现命令。

## 验收

```sh
cargo fmt --all --check
cargo test --release --workspace --all-features
cargo clippy --release --workspace --all-features --all-targets -- -D warnings
```

`test-policies` feature 会把 C4、C5 的测试策略加入注册表。下面的命令可在桌面菜单里查看和运行它们。

```sh
cargo run --release --features test-policies
```

见[验收报告](REPORT.md)里的 A、B 组推导与 C 组测量范围。

## 扩展

- 模拟器在 `crates/cache-core`，可以独立于 GPUI 构建和运行测试。新策略实现 `SetPolicy`，实现完整状态的 `Clone`，并向 `policy.rs` 的注册表添加 ID、名称及工厂。策略应把重放所需的状态保存在实例内。
- 新生成器在 `workload.rs` 注册稳定 ID、名称、参数规格和生成函数。桌面端根据规格渲染参数输入。
- 轨迹保存每步的事件与累计统计。引擎每 1024 步保存逻辑快照，共享检查点之间未修改的组。跳转最多重放 1023 步。
