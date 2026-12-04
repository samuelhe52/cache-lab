"""Draw the per-round hit counts after a working-set switch. Input: working-set-switch-rounds.csv from the aging_protected_lru example."""
import csv
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

here = Path(__file__).resolve().parent
rows = list(csv.reader(open(here / "working-set-switch-rounds.csv", encoding="utf-8")))
labels, data = rows[0][1:], rows[1:13]
rounds = [int(row[0]) for row in data]

plt.rcParams.update({"font.family": ["Source Han Sans CN"], "font.size": 9})
fig, ax = plt.subplots(figsize=(6.0, 2.8), dpi=200)
colors = ["#257de0", "#f47230", "#00b894", "#f2a600"]
markers = ["o", "s", "^", "D"]
styles = ["-", "-", "-", "--"]
sizes = [7, 5, 5, 4]
for index, (label, color, marker) in enumerate(zip(labels, colors, markers)):
    values = [int(row[index + 1]) for row in data]
    ax.plot(rounds, values, color=color, linewidth=2, linestyle=styles[index],
            marker=marker, markersize=sizes[index],
            markeredgecolor="white", markeredgewidth=1, label=label)
ax.set_xlabel("第二阶段轮次")
ax.set_ylabel("本轮命中数（共 8 次访问）")
ax.set_xticks(rounds)
ax.set_yticks([0, 2, 4, 6, 8])
ax.set_ylim(-0.6, 9)
ax.grid(axis="y", color="#e6e6e6", linewidth=0.8)
for side in ("top", "right"):
    ax.spines[side].set_visible(False)
for side in ("left", "bottom"):
    ax.spines[side].set_color("#999999")
ax.tick_params(colors="#666666")
ax.legend(loc="center right", frameon=False, fontsize=8, labelcolor="#191919")
fig.tight_layout()
fig.savefig(here / "working-set-switch-rounds.pdf")
fig.savefig(here / "working-set-switch-rounds.png")
