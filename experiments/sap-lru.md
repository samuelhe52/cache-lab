# SAP-LRU 初步实验

SAP-LRU 在 B8 解除了原 Protected LRU 的长期滞留，并在 B7 保住了大部分热点收益。确定性的 Aging Protected LRU 也能在 B8 恢复，恒定软保护的随机对照同样能恢复。采用衰减后，软保护随机策略恢复得更快。CMU 的两条教学轨迹上，SAP-LRU 的命中数与 LRU 相同。

## 策略与测量口径

令 `a` 为距上次访问的全局步数，`d` 为距上次命中的保护年龄。仅在组已满且缺失时决定淘汰。

| 策略 | 淘汰规则 |
|---|---|
| LRU | 淘汰 `a` 最大的块 |
| Random | 组内均匀抽样 |
| Protected LRU | 优先淘汰未保护块。全组受保护时按 LRU 淘汰并清位 |
| Stochastic LRU | 按 `softmax(a/τ)` 抽样 |
| Aging Protected LRU | 淘汰 `a/τ − β·P·exp(−d/T)` 最大的块，分数相同选较老者 |
| SAP-LRU | 按 `softmax(a/τ − β·P·exp(−d/T))` 抽样 |
| SAP-LRU 恒定软保护 | 相同 Softmax，保护项为 `β·P`。实验用 `T=10³⁰` 实现，所有实测年龄的衰减因子均舍入为 1 |

命中将 `P` 置 1 并刷新保护年龄，装入将 `P` 清零。默认 `τ=10`、`T=20`、`β=3`。组内时钟只在该组实际替换时增加一次，当前替换也计入。全局时钟按访问步递增。两种时钟只影响 `d`。比较相同数值的 T 时，衰减的实际快慢也会随访问分布而变。

所有实验从空 Cache 开始。每个随机策略采用种子 0–31，同一用例和容量下输入轨迹固定。确定性策略运行一次。下文的方差为 32 个种子命中率的样本方差，单位为百分点²。合成轨迹使用 128 B、16 B 块、4 组 2 路。

## B7 与 B8

恢复定义为切换后第一次完整命中一轮八个块。恢复轮数只在达到该条件的运行上求平均。B8 前四轮命中率反映切换初期的代价。

| 策略 | B7 命中率 | B8 命中率 | B8 前四轮命中率 | B8 平均恢复轮数 |
|---|---:|---:|---:|---:|
| LRU | 25.00% | 98.51% | 75.00% | 2.00 |
| Random | 31.16% | 97.97% | 61.33% | 3.44 |
| Protected LRU | 49.75% | 0.50% | 0.00% | 100 轮内未恢复 |
| Stochastic LRU | 32.16% | 98.24% | 68.16% | 2.97 |
| Aging Protected LRU · 组内 | 49.75% | 96.04% | 12.50% | 5.00 |
| Aging Protected LRU · 全局 | 49.75% | 97.03% | 37.50% | 4.00 |
| SAP-LRU · 组内 | 46.93% | 96.88% | 34.47% | 4.84 |
| SAP-LRU · 全局 | 44.87% | 97.59% | 51.56% | 3.88 |
| SAP-LRU · 恒定软保护 | 47.37% | 96.57% | 28.32% | 5.41 |

B8 中两个 SAP-LRU 时钟和恒定软保护均为 32/32 恢复。确定性 Aging Protected LRU 在两种时钟下也恢复。组内 SAP-LRU 相比恒定软保护平均快 0.56 轮，B7 少 0.44 个百分点。恒定软保护已有退出滞留的能力，因此原 Protected LRU 与 SAP-LRU 的巨大差距不能全部归给 Aging。

## 扫描强度和切换频率

扫描实验保持 800 次热点访问，改变每轮新扫描块数。下表用热点访问作为分母，便于比较不同扫描强度。扫描块只访问一次。

| 每轮扫描块数 | LRU | Protected LRU | Aging Protected LRU · 组内 | SAP-LRU · 组内 | SAP-LRU · 全局 |
|---:|---:|---:|---:|---:|---:|
| 0 | 99.50% | 99.50% | 99.50% | 99.50% | 99.50% |
| 4 | 99.50% | 99.50% | 99.50% | 98.38% | 97.73% |
| 8 | 50.00% | 99.50% | 99.50% | 93.87% | 89.74% |
| 16 | 50.00% | 99.50% | 99.50% | 78.61% | 64.84% |
| 32 | 50.00% | 99.50% | 50.00% | 51.51% | 50.02% |

周期切换先按 B8 预热旧热点，再在每个阶段访问八个全新的块。每个频率固定评估 1024 轮。下表为总体命中率，含相同的八次预热访问。阶段越短，冷启动占比越高，比较重点是同一阶段长度下的策略差异。

| 每阶段轮数 | LRU | Protected LRU | Aging Protected LRU · 组内 | SAP-LRU · 组内 | SAP-LRU · 全局 |
|---:|---:|---:|---:|---:|---:|
| 2 | 50.00% | 0.05% | 12.54% | 21.19% | 24.90% |
| 8 | 87.46% | 0.05% | 56.24% | 69.68% | 76.93% |
| 32 | 96.83% | 0.05% | 89.02% | 92.46% | 94.16% |
| 128 | 99.17% | 0.05% | 97.22% | 98.06% | 98.51% |

两轮就切换时，SAP-LRU 的组内与全局时钟分别在 198/16384 和 401/16384 个「阶段 × 种子」中达到整轮全命中。LRU 每阶段都在第 2 轮恢复。阶段长度达到 8 轮时，两种 SAP-LRU 时钟的所测阶段均能恢复。

在默认组内时钟下，单独把 `β` 从 3 增至 6，使 B7 从 46.93% 升至 49.53%，B8 的恢复时间从 4.84 增至 6.81 轮。把 `T` 从 20 缩至 5，B8 恢复缩短为 4.03 轮，B7 降至 44.88%。把 `τ` 缩至 2，B8 恢复为 3.00 轮，B7 降至 41.54%。这些是单因素比较，未据此选定最优参数。

## 真实访存轨迹

使用 CMU CS:APP Cache Lab 自学包的 `long.trace` 和 `trans.trace`。保留 `L` 和 `M` 的读部分，按每个触及的 64 B 块计一次读取，得到 249001 和 176 次访问。用 4 路配置回放。首轮采用 4 KiB，观察到高命中率后追加 1 KiB 和 512 B。两份轨迹均来自 Valgrind，短轨迹和相近的工作集限制了结论的外推。[课程资料](https://csapp.cs.cmu.edu/3e/cachelab.pdf)

括号内为样本方差，格式为「平均命中率（方差）」。

| 轨迹 | 容量 | LRU | Random | Stochastic LRU | SAP-LRU · 组内 | SAP-LRU · 全局 |
|---|---:|---:|---:|---:|---:|---:|
| long | 4 KiB | 99.5872% | 99.5068%（0.000202） | 99.5872%（0） | 99.5872%（0） | 99.5872%（0） |
| long | 1 KiB | 99.3815% | 99.2442%（0.000133） | 99.3815%（0） | 99.3815%（0） | 99.3815%（0） |
| long | 512 B | 99.1759% | 99.0924%（0.000193） | 99.1759%（0） | 99.1759%（0） | 99.1759%（0） |
| trans | 三个容量 | 97.1591% | 97.1591%（0） | 97.1591%（0） | 97.1591%（0） | 97.1591%（0） |

Protected LRU、两种时钟的 Aging Protected LRU 和恒定软保护对照也与 LRU 的最终命中数相同。这里的零方差指本次测到的最终计数一致。

## 复现与验证

```sh
mkdir -p target/sap-lru
curl --fail --location https://csapp.cs.cmu.edu/3e/cachelab-handout.tar \
  -o target/sap-lru/cachelab-handout.tar
tar -xOf target/sap-lru/cachelab-handout.tar cachelab-handout/traces/long.trace \
  > target/sap-lru/long.trace
tar -xOf target/sap-lru/cachelab-handout.tar cachelab-handout/traces/trans.trace \
  > target/sap-lru/trans.trace
cargo run --release --locked -p cache-core --example sap_lru -- \
  target/sap-lru/long.trace target/sap-lru/trans.trace > target/sap-lru/results.tsv
cargo test --release --locked --workspace --all-features
```

`results.tsv` 有 3072 行逐次运行结果，包含参数、种子、Cache 配置、事件计数和恢复指标。按用例、容量、策略、时钟及参数分组。命中率取 `100 × hits / accesses`，恢复率取 `sum(recovered) / sum(phases)`，条件恢复轮数取 `sum(total_recovery_rounds) / sum(recovered)`。

| 文件 | SHA-256 |
|---|---|
| long.trace | `b02653b0585199a3b5ac7ba19877d6acd1c1125eec4077584152f1a2522f273a` |
| trans.trace | `82b6f31def792b685ff3de2de22958f1b7f9d3d1c1971419a32a5f8fa5808cac` |
| results.tsv | `9b00219d5d7844b896ea1e37958dace9884db5bc50f5ff9852ed92edb9d9f42e` |

测试覆盖 Softmax 公式和温度极限、两种衰减时钟、`β=0` 的策略等价性、固定种子重放和 GPUI 参数传递。同一 Apple M1 Pro 上，默认配置用一百万次热点随机访问运行 SAP-LRU / LRU 双策略，核心构建轨迹耗时 111.2 ms，所测跨检查点跳转最长 140.1 µs。该计时范围是模拟核心。

LRFU 已使用指数折扣结合近期性和历史频次，RRIP 则从预测再次引用间隔入手研究扫描及抖动。SAP-LRU 在本实验里只衰减命中产生的保护项，然后对淘汰分数做 Softmax。当前实现和实验用于比较机制，尚未验证新颖性。[LRFU 原论文](https://u.cs.biu.ac.il/~wisemay/2os/lru/lrfu.pdf) · [RRIP 原论文](https://jaleels.org/ajaleel/publications/isca2010-rrip.pdf)
