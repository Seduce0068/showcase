# Seduce0068 Public Showcase

Rust・Linux・AI エージェント開発に関する公開プロジェクトおよび設計知見の統合エントリーポイントです。外部共有・ポートフォリオ閲覧時は、このリポジトリから各公開プロジェクトへ辿れます。一覧はフォークリポジトリを除く主要公開プロジェクトを中心に掲載しています。

## エンタープライズ導入の方へ（役割別ナビ）

企業・組織で導入・構築・運用を検討される場合は、目的に応じて [public-notes](https://github.com/Seduce0068/public-notes) のテンプレートから参照してください（個人運用例をそのまま持ち込まず、自社の IdP・ネットワーク・秘密管理・監査基盤へ差し替える前提で構成しています）。

| 役割 | 最初に見る資料 | 内容 |
| --- | --- | --- |
| 経営・部長・PM | [段階導入ロードマップ](https://github.com/Seduce0068/public-notes/blob/master/notes/2026-12-28-enterprise-adoption-roadmap.md) | Phase 0〜3 の進め方、Go/No-Go 基準、AGPL-3.0 / MIT ライセンス確認点 |
| アーキテクト・SRE | [リファレンス構成案 3 パターン](https://github.com/Seduce0068/public-notes/blob/master/notes/2026-12-28-enterprise-reference-architectures.md) | 小規模クラウド中心 / 中規模ハイブリッド・VPN / 高規制・完全閉域の比較と境界図 |
| 情シス・インフラ | [既存企業基盤への差し替えマップ](https://github.com/Seduce0068/public-notes/blob/master/notes/2026-12-28-enterprise-component-mapping.md) | Entra ID / Okta、社内プロキシ、GHES / GitLab、Vault、K8s / SIEM との対応表 |
| セキュリティ・運用 | [運用・権限分離・監査 Runbook](https://github.com/Seduce0068/public-notes/blob/master/notes/2026-12-28-enterprise-operations-and-sod-runbook.md) | `Author-Harness != Reviewer-Harness`、RACI、Kill Switch、`patch-gate` 更新審査、監査証跡 |
| 決裁・法務・推進 | [導入前チェックリスト＆稟議雛形](https://github.com/Seduce0068/public-notes/blob/master/notes/2026-12-28-enterprise-checklist-and-approval-template.md) | Tier 0/1/2 情報区分、持ち込み禁止データ、コスト見積もり枠、コピー用稟議テンプレ |

## 公開プロジェクト一覧

### AI エージェント・設定・ブリッジ・CI 基盤

| リポジトリ | 概要 |
| --- | --- |
| [agents-template](https://github.com/Seduce0068/agents-template) | ハーネス非依存のエージェント設定・スキル・規約テンプレート |
| [pocket-id-template](https://github.com/Seduce0068/pocket-id-template) | Pocket ID（パスキー認証 OIDC）の Docker Compose テンプレート |
| [antigravity-config-template](https://github.com/Seduce0068/antigravity-config-template) | Antigravity 向け設定テンプレート |
| [memory-mcp-template](https://github.com/Seduce0068/memory-mcp-template) | メモリ MCP サーバのテンプレート |
| [muse-hub-template](https://github.com/Seduce0068/muse-hub-template) | Muse 向けハブ（ナレッジ／ツール）のテンプレート |
| [policy-guard](https://github.com/Seduce0068/policy-guard) | Lean 4 + Rust による AI エージェント向けポリシーガード |
| [workflows](https://github.com/Seduce0068/workflows) | 再利用可能な共通 GitHub Actions（`rust-gates` / `secret-gates` / `security-gates` / `pr-harness-guard` / `lint-gates`） |
| [public-notes](https://github.com/Seduce0068/public-notes) | OKF 形式の技術設計ノート・ADR・LLM 評価レポート集 |
| [pc-bridge-mcp-template](https://github.com/Seduce0068/pc-bridge-mcp-template) | Rust 製リモート PC / モバイル操作ブリッジ MCP サーバーテンプレート |
| [agent-hub-template](https://github.com/Seduce0068/agent-hub-template) | マルチハーネス状態集計コレクター・アーキテクチャ可視化テンプレート |
| [passkey-gateway-template](https://github.com/Seduce0068/passkey-gateway-template) | Cloudflare Tunnel + Pocket ID + oauth2-proxy + Caddy パスキーゲートウェイテンプレート |
| [opencode-settings-template](https://github.com/Seduce0068/opencode-settings-template) | OpenCode グローバル設定・カスタムエージェント・コマンド・MCP ランチャーテンプレート |
| [dsh-config](https://github.com/Seduce0068/dsh-config) | DSH の設定・環境エクスポート（サニタイズ済み、シークレットなし） |
| [dsh-gitbash-win](https://github.com/Seduce0068/dsh-gitbash-win) | Windows 環境向け Git Bash 接続プラグイン（DSH 用） |
| [jarvis-template](https://github.com/Seduce0068/jarvis-template) | OpenCode V2 + Rust サイドカーの個人AIシステムテンプレート |
| [patch-gate](https://github.com/Seduce0068/patch-gate) | 依存ゼロ Rust 製の上流パッチ fail-closed 検証（Gate 0–4）＆ Atomic 昇格 CLI |
| [openclaw-workspace](https://github.com/Seduce0068/openclaw-workspace) | OpenClaw エージェントのワークスペース設定テンプレート（過去検証・保管用、現行のマルチハーネス設定は `agents-template` を参照） |

### Rust デスクトップ / ランタイム（継続開発）

| リポジトリ | 概要 |
| --- | --- |
| [gpui-task-manager](https://github.com/Seduce0068/gpui-task-manager) | GPUI 製のクロスプラットフォーム・システムタスクマネージャー（native + wasm） |
| [gpui-file-explorer](https://github.com/Seduce0068/gpui-file-explorer) | GPUI 製のクロスプラットフォーム・ファイルエクスプローラー |
| [openrustbooks](https://github.com/Seduce0068/openrustbooks) | Rust 製電子書籍リーダー（開発中） |
| [cordis-rs](https://github.com/Seduce0068/cordis-rs) | Rust 製 Cordis 互換プラグインランタイム |

### PoC・試作リポジトリ

| リポジトリ | 概要 |
| --- | --- |
| [bitwarden-gpui-poc](https://github.com/Seduce0068/bitwarden-gpui-poc) | GPUI 製 Bitwarden / Vaultwarden クライアント PoC |
| [dsh-gpui-client-poc](https://github.com/Seduce0068/dsh-gpui-client-poc) | GPUI ネイティブチャットクライアント PoC（cordis-rs への headless ブリッジ） |
| [openIllustration](https://github.com/Seduce0068/openIllustration) | Rust / Leptos / libSQL / IPFS によるイラスト・小説プラットフォーム試作 |
| [rag-poc](https://github.com/Seduce0068/rag-poc) | ローカル RAG（ragcore）の検証用リポジトリ |

### Linux システムユーティリティ

| リポジトリ | 概要 |
| --- | --- |
| [system-all-update](https://github.com/Seduce0068/system-all-update) | Ubuntu 系 / Termux 向けの依存ゼロ Rust システム一括更新ツール |
| [linux-auto-update-template](https://github.com/Seduce0068/linux-auto-update-template) | Ubuntu/Kubuntu 向けユーザー／システム自動更新（Rust）・APT・systemd・fast-forward Git 同期テンプレート |
| [linux-system-diagnostics](https://github.com/Seduce0068/linux-system-diagnostics) | Linux 向けシステム・ネットワーク診断ツール（Rust） |
| [howdy-notifier](https://github.com/Seduce0068/howdy-notifier) | Howdy 顔認証の通知ユーティリティ（Rust） |
| [KubuntuStrageCleanRustscript](https://github.com/Seduce0068/KubuntuStrageCleanRustscript) | 巨大・不要ディレクトリを特定する Rust 製ストレージスキャンツール |

### Windows システムユーティリティ

| リポジトリ | 概要 |
| --- | --- |
| [windows-auto-update-template](https://github.com/Seduce0068/windows-auto-update-template) | Windows 向けユーザー／システム自動更新（依存ゼロ Rust）・タスクスケジューラ（`schtasks`）・fast-forward Git 同期テンプレート |
| [windows-system-diagnostics](https://github.com/Seduce0068/windows-system-diagnostics) | Windows 向け依存ゼロ Rust システム・ネットワーク・DNS・時刻同期・サービス診断 CLI（`snapshot` / `diff` / `watch`） |

### 知識ベース・スクリプト・プロフィール

| リポジトリ | 概要 |
| --- | --- |
| [knowledge](https://github.com/Seduce0068/knowledge) | 個人知識ベース（Rust ドキュメント等） |
| [userscript](https://github.com/Seduce0068/userscript) | Violentmonkey 向けユーザースクリプト集と配布 URL 一覧 |
| [Seduce0068](https://github.com/Seduce0068/Seduce0068) | GitHub プロフィールリポジトリ（個人開発の集約） |

### 一括クローン（`.git` 付き URL リスト）

上の表はブラウザでの閲覧しやすさを優先して `.git` なしのリンクにしています。
全リポジトリを一括クローンしたい場合や `.git` 付きの正規 URL が必要なツールから参照する場合は、[`repos.txt`](./repos.txt) を利用してください（Windows 環境は Git Bash での実行を推奨）。

```bash
# 1. 本リポジトリを clone 済みの場合（既存ディレクトリは自動スキップ）
grep -v '^[[:space:]]*\(#\|$\)' repos.txt | while IFS= read -r url; do
  dir="$(basename "$url" .git)"
  [ -d "$dir/.git" ] && echo "SKIP $dir" || git clone "$url"
done
```

```bash
# 2. showcase を clone せずに直接一括クローンする場合
curl -fsSL https://raw.githubusercontent.com/Seduce0068/showcase/master/repos.txt \
  | grep -v '^[[:space:]]*\(#\|$\)' \
  | while IFS= read -r url; do
      dir="$(basename "$url" .git)"
      [ -d "$dir/.git" ] && echo "SKIP $dir" || git clone "$url"
    done
```

## 非開発・物理タスクへの汎用応用（ハーネス設計の転用）

本リポジトリ群の AI ハーネス設計（規約・検証ゲート・知識蓄積・引き継ぎ形式）はソフトウェア開発に限定されず、**「役割・ルール（`AGENTS.md`）」「検証ゲート（`workflows` / チェックリスト）」「構造化ログ・知識蓄積（OKF / `agent-hub-template`）」**を差し替えることで、スポーツ・勉強・一般業務・設計・要件定義・壁打ちなど幅広いタスクへカスタムできます。

| 領域 | 規約・ルール（`AGENTS.md` 相当） | 検証ゲート（`workflows` 相当） | 知識蓄積（OKF / `public-notes` 相当） |
| --- | --- | --- | --- |
| スポーツ | 目的、怪我防止ライン、練習頻度・機材制約 | フォーム確認項目、負荷上限、回復チェック | 練習ログ、課題と改善策、メニュー振り返り |
| 勉強 | 試験範囲、到達目標、解説の粒度・禁止事項 | 小テスト、誤答原因チェック、根拠確認 | 要点カード、つまずき記録、復習計画 |
| 業務 | 社内ルール、承認フロー、機密区分 | 必須項目漏れ、表記ゆれ、根拠リンク確認 | 手順書（Runbook）、定型テンプレ、判断履歴 |
| 設計・要件定義 | 非機能要件、対象外範囲、用語・優先度 | 曖昧表現排除、受け入れ条件、矛盾検出 | ADR（設計判断記録）、合意事項、未決課題 |
| 壁打ち | 役割（批判役・編集者等）、脱線許容度 | 前提検証、反論・リスク洗い出し | 論点整理、採用アイデア、次回への宿題 |

### 物理が絡むタスクへの適用ポイント

計測・運動・現場作業など物理世界が絡むタスクでも、AI に生データ集計や現場判断を直接委ねず、境界を 3 層に分離することで同じハーネス構造をそのまま活かせます。

- **収集データの固定配置**: 動画・センサーログ・計測値の保存先、命名規則、単位・タイムスタンプ（RFC 3339）を固定し、AI が参照先を推測しない状態にする。
- **単一導線（Intake → Review → Next）**: 計測からデータ投入・前処理・振り返り・次回メニュー更新までの入口を一本化する。
- **決定論的スクリプトへの処理オフロード**: 単位換算・移動平均・欠損／外れ値検出・閾値判定などの再現性が必須の処理は検証済みスクリプトに任せ、AI には差分解釈・仮説出し・次サイクル調整案に集中させる（機器誤差や安全停止の最終判断は人間側の明示ルールとして残す）。

## 職場・チームでの転用を検討される方へ（AI 抽出用プロンプト）

ツール本体をそのまま導入しなくても、職場で許可されている AI（Copilot / ChatGPT / Gemini 等）へ下のプロンプトを渡すと、設計思想・チェックリスト・運用ルールだけを抜き出せます。

```text
以下の公開リポジトリ群（特に `README.md` および各リポジトリに存在する `docs/`・`adr/`・`index.md`・`notes/`・`reports/` 等）を読み込み、一般の職場環境でも転用できる知見だけを日本語で抽出してください。
- https://github.com/Seduce0068/showcase
- https://github.com/Seduce0068/agents-template
- https://github.com/Seduce0068/public-notes
- https://github.com/Seduce0068/workflows

【抽出の条件】
- 個人環境固有の設定（特定 OS、独自 CLI、ローカルツール本体）は除外すること
- セキュリティ承認なしで今日から真似できる「運用ルール・ドキュメント構造・チェックリスト・設計判断」を優先すること
- 推測とリポジトリ内の明示記述を分けて示すこと

【出力形式】
1. すぐ転用できる仕組み・ルール（上位 3 件）: 何を解決するか／どう真似するか
2. 既存の職場ツールで代替できる要素: 社内チャット・ドキュメント・標準 AI だけで再現できる部分
3. 導入時の注意点: 権限・セキュリティ・運用負荷の観点で気をつけるべき点
4. 自部署への適用案: 次の業務課題に当てはめる場合の最小ステップ（課題：ここに自部署の課題を 1 行記入。未記入なら一般的な IT・事務部門を想定）
```

## セキュリティ・品質方針

- 共通ワークフロー（`rust-gates.yml` / `secret-gates.yml` / `security-gates.yml` / `pr-harness-guard.yml` / `lint-gates.yml`）を提供しています（採用状況はリポジトリごとに異なります）。
- 個人環境固有の設定・ドメイン・運用ログは公開リポジトリから分離しています。

### アーカイブ生成時の取り扱い注意

- `scripts/export_public_repos_md.rs` / `export-public-repos-archive` workflow は、公開リポジトリの内容を Markdown アーカイブへ再集約します。元リポジトリに既に混入している秘密・個人情報を検知/除去するものではないため、公開元リポジトリの衛生維持が前提です。
- `--include-private`（および `--allow-private-repo` / `--allow-private-repos-file`）は private リポジトリを含める明示 opt-in です。`--upload-notebook` は生成した Markdown を Gemini Notebook API へ外部送信する opt-in で、`NOTEBOOK_ACCESS_TOKEN`（未指定時は gcloud ADC）を使用します。信頼できる環境・最小権限トークンでのみ実行してください。
- GitHub トークンは private 取得時の認可に使われます（`GITHUB_TOKEN` / `gh auth token`）。スクリプトはトークンを argv に載せない実装ですが、CI secrets・実行ログ・生成物の取り扱いは別途管理してください。

## ライセンス

[AGPL-3.0-or-later](./LICENSE)

- **コード・設定テンプレートの複製・改変・再配布**：各リポジトリのライセンス（主に AGPL-3.0-or-later、`patch-gate` は MIT など、各リポジトリの LICENSE を確認）に従います。
- **一般的な設計思想・運用ルール・チェックリストの参考**：コードや文面の直接流用を行わず、概念・手順を参考に独自の運用ルールや実装を作成する場合は、一般にアイデアや手順は著作権の保護対象外とされますが、個別の利用可否は法的助言ではないため、必要に応じて専門家に確認してください。

## 支援について / Support

これらのソフトウェア・資料は無料で利用できます。開発の応援として、JPYC によるコーヒー 1 杯分の任意支援をいただけると励みになります（対価・優先サポート等の見返りはありません）。

This software and its documentation are free to use. Voluntary JPYC tips are appreciated if you find them helpful (no perks or priority support are provided in return).

- **OpenPay（QR / ウォレット接続・Tip link）**: [OpenPay (JPYC)](https://open-pay.jp/tip/0x0489763d8eE34767ef409A814f274B1f46D45f9C?token=jpyc&name=Seduce0068&color=%232563eb)
- **直接送金 / Direct transfer（Polygon 推奨 / Polygon recommended）**: `0x0489763d8eE34767ef409A814f274B1f46D45f9C`
  - 同一アドレスで Avalanche C-Chain / Kaia / Ethereum 上の JPYC も受け取れますが、ガス代を抑えるため Polygon での送金を推奨しています。
  - The same address also accepts JPYC on Avalanche C-Chain, Kaia, and Ethereum, though Polygon is recommended for low gas fees.
