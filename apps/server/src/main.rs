//! mobot 服务端入口。

use anyhow::Context;
use clap::{Parser, Subcommand};
use mobot_server::{AppState, Config, app, users};
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "mobot", version, about = "mobot 云端常驻 AI 助手服务")]
struct Cli {
    /// 数据目录：SQLite 文件、主密钥都在这里。
    #[arg(long, env = "MOBOT_DATA_DIR", default_value = "./data", global = true)]
    data_dir: PathBuf,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// 启动 HTTP 服务（默认）。
    Serve {
        #[arg(long, env = "MOBOT_BIND", default_value = "127.0.0.1:8080")]
        bind: SocketAddr,
    },
    /// 创建管理员；密码从环境变量 MOBOT_ADMIN_PASSWORD 读取，避免出现在命令历史里。
    CreateAdmin {
        #[arg(long)]
        username: String,
        #[arg(long, env = "MOBOT_ADMIN_PASSWORD", hide_env_values = true)]
        password: String,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn".into()),
        )
        .init();
    let cli = Cli::parse();
    let state = AppState::open(&Config {
        data_dir: cli.data_dir,
    })
    .await?;

    match cli.cmd.unwrap_or(Cmd::Serve {
        bind: "127.0.0.1:8080".parse()?,
    }) {
        Cmd::Serve { bind } => {
            let listener = tokio::net::TcpListener::bind(bind)
                .await
                .with_context(|| format!("监听 {bind}"))?;
            tracing::info!(%bind, version = env!("CARGO_PKG_VERSION"), "mobot 已启动");
            mobot_server::tasks::spawn_scheduler(state.clone());
            axum::serve(
                listener,
                app(state).into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown())
            .await?;
        }
        Cmd::CreateAdmin { username, password } => {
            let u = users::create(
                &state,
                None,
                &username,
                None,
                &password,
                mobot_core::user::Role::Admin,
            )
            .await
            .map_err(|e| anyhow::anyhow!("{}", e.message()))?;
            println!("已创建管理员 {}（id {}）", u.username, u.id);
        }
    }
    Ok(())
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("收到退出信号，等待请求结束");
}
