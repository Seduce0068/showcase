# Seduce0068 Public Showcase

Rust・Linux・AI エージェント開発に関する公開プロジェクトおよび設計知見の統合エントリーポイントです。外部共有・ポートフォリオ閲覧時は、このリポジトリから各公開プロジェクトへ辿れます。一覧はフォークリポジトリを除く主要公開プロジェクトを中心に掲載しています。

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

### 知識ベース・スクリプト・プロフィール

| リポジトリ | 概要 |
| --- | --- |
| [knowledge](https://github.com/Seduce0068/knowledge) | 個人知識ベース（Rust ドキュメント等） |
| [userscript](https://github.com/Seduce0068/userscript) | Violentmonkey 向けユーザースクリプト集と配布 URL 一覧 |
| [Seduce0068](https://github.com/Seduce0068/Seduce0068) | GitHub プロフィールリポジトリ（個人開発の集約） |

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

## ライセンス

[AGPL-3.0-or-later](./LICENSE)

- **コード・設定テンプレートの複製・改変・再配布**：各リポジトリのライセンス（主に AGPL-3.0-or-later、`patch-gate` は MIT など、各リポジトリの LICENSE を確認）に従います。
- **一般的な設計思想・運用ルール・チェックリストの参考**：コードや文面の直接流用を行わず、概念・手順を参考に独自の運用ルールや実装を作成する場合は、一般にアイデアや手順は著作権の保護対象外とされますが、個別の利用可否は法的助言ではないため、必要に応じて専門家に確認してください。
