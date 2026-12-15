# Seduce0068 Public Showcase

Rust・Linux・AI エージェント開発に関する公開プロジェクトおよび設計知見の統合エントリーポイントです。外部共有・ポートフォリオ閲覧時は、このリポジトリから各公開プロジェクトへ辿れます。

## 公開プロジェクト一覧

### AI エージェント・設定・ブリッジ・CI 基盤
| リポジトリ | 概要 |
| --- | --- |
| [agents-template](https://github.com/Seduce0068/agents-template) | ハーネス非依存のエージェント設定・スキル・規約テンプレート |
| [policy-guard](https://github.com/Seduce0068/policy-guard) | Lean 4 + Rust による AI エージェント向けポリシーガード |
| [workflows](https://github.com/Seduce0068/workflows) | 再利用可能な Rust CI / セキュリティゲート（GitHub Actions） |
| [public-notes](https://github.com/Seduce0068/public-notes) | OKF 形式の技術設計ノート・ADR・LLM 評価レポート集 |
| [pc-bridge-mcp-template](https://github.com/Seduce0068/pc-bridge-mcp-template) | Rust 製リモート PC / モバイル操作ブリッジ MCP サーバーテンプレート |
| [agent-hub-template](https://github.com/Seduce0068/agent-hub-template) | マルチハーネス状態集計コレクター・アーキテクチャ可視化テンプレート |
| [passkey-gateway-template](https://github.com/Seduce0068/passkey-gateway-template) | Cloudflare Tunnel + Pocket ID + oauth2-proxy + Caddy パスキーゲートウェイテンプレート |
| [opencode-settings-template](https://github.com/Seduce0068/opencode-settings-template) | OpenCode グローバル設定・カスタムエージェント・コマンド・MCP ランチャーテンプレート |
| [dsh-config](https://github.com/Seduce0068/dsh-config) | DSH の設定・環境エクスポート（サニタイズ済み、シークレットなし） |
| [jarvis-template](https://github.com/Seduce0068/jarvis-template) | OpenCode V2 + Rust サイドカーの個人AIシステムテンプレート |
| [patch-gate](https://github.com/Seduce0068/patch-gate) | DSH の上流更新とローカルパッチの fail-closed 検証ゲート（Gate 0–4） |
| [openclaw-workspace](https://github.com/Seduce0068/openclaw-workspace) | OpenClaw エージェントのワークスペース設定 |

### Rust デスクトップ / Web アプリ（GPUI / Leptos）
| リポジトリ | 概要 |
| --- | --- |
| [gpui-task-manager](https://github.com/Seduce0068/gpui-task-manager) | GPUI 製のクロスプラットフォーム・システムタスクマネージャー（native + wasm） |
| [gpui-file-explorer](https://github.com/Seduce0068/gpui-file-explorer) | GPUI 製のクロスプラットフォーム・ファイルエクスプローラー |
| [openrustbooks](https://github.com/Seduce0068/openrustbooks) | Rust 製電子書籍リーダー（開発中） |
| [bitwarden-gpui-poc](https://github.com/Seduce0068/bitwarden-gpui-poc) | GPUI 製 Bitwarden / Vaultwarden クライアント PoC |
| [openIllustration](https://github.com/Seduce0068/openIllustration) | Rust / Leptos / libSQL / IPFS によるイラスト・小説プラットフォーム試作 |
| [cordis-rs](https://github.com/Seduce0068/cordis-rs) | Rust 製 Cordis 互換プラグインランタイム |
| [dsh-gpui-client-poc](https://github.com/Seduce0068/dsh-gpui-client-poc) | GPUI ネイティブチャットクライアント PoC（cordis-rs への headless ブリッジ） |

### Linux システムユーティリティ
| リポジトリ | 概要 |
| --- | --- |
| [system-all-update](https://github.com/Seduce0068/system-all-update) | Ubuntu 系 / Termux 向けの依存ゼロ Rust システム一括更新ツール |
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
以下の公開リポジトリ群を読み込み、一般の職場環境でも転用できる知見だけを日本語で抽出してください。
- https://github.com/Seduce0068/agents-template
- https://github.com/Seduce0068/public-notes
- https://github.com/Seduce0068/workflows

【抽出条件】
1. 個人環境固有のツール導入を前提とせず、標準ツールと運用ルールで再現できる要素を優先すること
2. すぐ真似できる仕組み上位3件、代替手段、導入時の注意点、自部署への最小適用ステップに分けて出力すること
```

## セキュリティ・品質方針

- 全公開リポジトリでシークレットスキャン（`betterleaks`）および CI ゲート（`workflows`）を運用しています。
- 個人環境固有の設定・ドメイン・運用ログは公開リポジトリから分離しています。

## ライセンス

[AGPL-3.0-or-later](./LICENSE)
