.PHONY: all run check fmt clippy test bench experiments figure report clean-report

CARGO ?= cargo
PANDOC ?= pandoc
PYTHON ?= python3

REPORT := report/report.pdf
FIGURE := report/figures/working-set-switch-rounds.pdf
ROUNDS := report/figures/working-set-switch-rounds.csv
CORE_SOURCES := $(wildcard crates/cache-core/src/*.rs crates/cache-core/examples/*.rs)

all: check report

run:
	$(CARGO) run --release

check: fmt clippy test

fmt:
	$(CARGO) fmt --all --check

clippy:
	$(CARGO) clippy --release --workspace --all-features --all-targets -- -D warnings

test:
	$(CARGO) test --release --workspace --all-features

# Benchmark: one million accesses, single and paired policies.
bench:
	$(CARGO) test --release -p cache-core --all-features million_accesses_and_bounded_navigation -- --nocapture --test-threads=1

# Tables in section 7.4 of the report.
experiments:
	$(CARGO) run --release -p cache-core --example aging_protected_lru

figure: $(FIGURE)

$(ROUNDS): $(CORE_SOURCES)
	$(CARGO) run -q --release -p cache-core --example aging_protected_lru rounds > $@

$(FIGURE): $(ROUNDS) report/figures/plot_working_set_switch.py
	$(PYTHON) report/figures/plot_working_set_switch.py

report: $(REPORT)

# Needs pandoc and a TeX distribution with xelatex and ctex.
$(REPORT): report/report.md report/header.tex $(FIGURE) report/figures/ui.png
	cd report && $(PANDOC) report.md -o report.pdf --pdf-engine=xelatex \
		--include-in-header=header.tex \
		-V documentclass=ctexart -V papersize=a4 -V geometry:margin=2cm -V fontsize=11pt \
		-V linestretch=1.2 -V colorlinks -V linkcolor=linkblue -V urlcolor=linkblue -V citecolor=linkblue \
		-V mainfont="Source Han Serif SC" -V CJKmainfont="Source Han Serif SC" -V monofont="Maple Mono NF CN"

clean-report:
	rm -f $(REPORT)
