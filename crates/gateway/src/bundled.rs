//! The gateway executable and native clients bundle the stock plugins.

pub use mercury_gateway_core::{
    GatewayConfig, HostedRoomLease, METHODS, PeerIdentity, RunningGateway, SessionGrant,
    SessionOperation, SessionRoute, TlsConfig, client, messaging, replay, stock_plugins,
};
use std::{net::SocketAddr, path::Path, process::ExitCode};

pub use mercury_gateway_core::capture_report_environment;

/// Signal helpers. Only the `signal` feature registers profile methods.
#[cfg(feature = "signal-delivery")]
pub use mercury_signal_plugin as signal_delivery;

/// Install native providers before reading the first saved route or validating environment.
pub fn register_model_providers() -> anyhow::Result<()> {
    mercury_claude_api_plugin::register()
}

#[cfg(any(feature = "document", feature = "image-generation"))]
mod media_plugins;

pub struct Gateway;

const STOCK_MESSENGERS: &[messaging::StockAdapter] = &[
    mercury_discord_plugin::STOCK_ADAPTER,
    mercury_telegram_plugin::STOCK_ADAPTER,
    mercury_slack_plugin::STOCK_ADAPTER,
    mercury_whatsapp_plugin::LINKED_ADAPTER,
    mercury_whatsapp_plugin::CLOUD_ADAPTER,
    #[cfg(feature = "relay")]
    mercury_relay_plugin::STOCK_ADAPTER,
    #[cfg(feature = "irc")]
    mercury_irc_plugin::STOCK_ADAPTER,
    #[cfg(feature = "signal")]
    mercury_signal_plugin::STOCK_ADAPTER,
    #[cfg(feature = "feishu")]
    mercury_feishu_plugin::STOCK_ADAPTER,
    #[cfg(feature = "qqbot")]
    mercury_qqbot_plugin::STOCK_ADAPTER,
    #[cfg(feature = "matrix")]
    mercury_matrix_plugin::STOCK_ADAPTER,
    #[cfg(feature = "simplex")]
    mercury_simplex_plugin::STOCK_ADAPTER,
    #[cfg(feature = "mattermost")]
    mercury_mattermost_plugin::STOCK_ADAPTER,
    #[cfg(feature = "email")]
    mercury_email_plugin::STOCK_ADAPTER,
    #[cfg(feature = "ntfy")]
    mercury_ntfy_plugin::STOCK_ADAPTER,
    #[cfg(feature = "raft")]
    mercury_raft_plugin::STOCK_ADAPTER,
];

fn configure_optional_plugins(config: &mut GatewayConfig) {
    #[cfg(feature = "a2a")]
    {
        config.peer_adapter = Some(mercury_a2a_plugin::load);
    }
    #[cfg(feature = "moa")]
    {
        config.mixture_plugin =
            Some(|home, text, stop| Box::pin(mercury_moa_plugin::chat(home, text, stop)));
    }
    #[cfg(feature = "optimization")]
    {
        config.optimization_plugin = Some(mercury_gateway_core::OptimizationPlugin {
            refresh: mercury_optimization_plugin::refresh,
            prepare_summary: mercury_optimization_plugin::prepare_summary,
        });
    }
    #[cfg(feature = "computer-use")]
    config.plugin_tools.push(std::sync::Arc::new(
        mercury_computer_use_plugin::ComputerUse,
    ));
    #[cfg(feature = "browser")]
    config
        .plugin_tools
        .push(std::sync::Arc::new(mercury_computer_use_plugin::Browser));
    #[cfg(feature = "image-generation")]
    {
        config.image_plugin = Some(mercury_gateway_core::stock_plugins::ImageClient {
            request: mercury_image_plugin::request,
            read: media_plugins::read_image,
        });
    }
    #[cfg(not(any(
        feature = "optimization",
        feature = "a2a",
        feature = "image-generation",
        feature = "computer-use",
        feature = "browser",
        feature = "moa"
    )))]
    let _ = config;
}

fn configure_document(config: &mut GatewayConfig) {
    #[cfg(feature = "document")]
    {
        config.document_plugin = Some(mercury_gateway_core::stock_plugins::DocumentPlugin {
            available: mercury_pdf_plugin::available,
            render: media_plugins::render_document,
        });
    }
    #[cfg(not(feature = "document"))]
    let _ = config;
}

fn configure_stock_plugins(config: &mut GatewayConfig) {
    configure_optional_plugins(config);
    configure_document(config);
    #[cfg(feature = "handoff")]
    {
        config.messaging_plugin = Some(mercury_handoff_plugin::PLUGIN);
    }
    #[cfg(feature = "prompt-history")]
    {
        use mercury_local_prompt_history_plugin as history;
        config.prompt_history = Some(stock_plugins::PromptHistoryPlugin {
            consent: history::consent,
            list: history::list_for,
            add: history::add_for,
        });
    }
    config.stock_adapters.extend_from_slice(STOCK_MESSENGERS);
    config.worker_plugin = Some(mercury_kanban_plugin::PLUGIN);
    config.teams_plugin = Some(stock_plugins::TeamsPlugin {
        load: mercury_teams_plugin::load,
        initialize: mercury_teams_plugin::initialize,
    });
}

#[cfg(feature = "document")]
#[test]
fn stock_document_plugin_errors_when_the_renderer_cannot_render() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.pdf");
    assert!(
        media_plugins::render_document(
            &missing,
            dir.path(),
            1,
            1,
            std::time::Duration::from_secs(5),
        )
        .is_err()
    );
}

#[test]
fn bundled_provider_registration_exposes_the_paid_claude_adapter() {
    register_model_providers().unwrap();
    let id = mercury_engine::model_provider::PluginId::lookup("claude-api").unwrap();
    assert_eq!(id.provider().base_url, mercury_engine::ANTHROPIC);
}

#[test]
fn stock_gateway_installs_the_optimization_policy_only_when_bundled() {
    let mut config = GatewayConfig::new("fixture", Default::default());
    assert!(config.plugin_tools.is_empty());
    assert!(config.mixture_plugin.is_none());
    assert!(config.optimization_plugin.is_none());
    assert!(config.document_plugin.is_none());
    assert!(config.image_plugin.is_none());
    assert!(config.prompt_history.is_none());
    assert!(config.messaging_plugin.is_none());
    assert!(config.peer_adapter.is_none());
    assert!(config.teams_plugin.is_none());
    configure_stock_plugins(&mut config);
    assert_eq!(
        config.optimization_plugin.is_some(),
        cfg!(feature = "optimization")
    );
    assert_eq!(
        config
            .plugin_tools
            .iter()
            .any(|tool| tool.name() == "computer_use"),
        cfg!(feature = "computer-use")
    );
    assert_eq!(
        config
            .plugin_tools
            .iter()
            .any(|tool| tool.name() == "browser"),
        cfg!(feature = "browser")
    );
    assert_eq!(config.mixture_plugin.is_some(), cfg!(feature = "moa"));
    assert_eq!(config.document_plugin.is_some(), cfg!(feature = "document"));
    assert_eq!(
        config.image_plugin.is_some(),
        cfg!(feature = "image-generation")
    );
    assert_eq!(
        config.prompt_history.is_some(),
        cfg!(feature = "prompt-history")
    );
    assert_eq!(config.messaging_plugin.is_some(), cfg!(feature = "handoff"));
    assert_eq!(config.peer_adapter.is_some(), cfg!(feature = "a2a"));
    assert!(config.teams_plugin.is_some());
    assert_eq!(config.stock_adapters.len(), STOCK_MESSENGERS.len());
}

impl Gateway {
    pub async fn start(mut config: GatewayConfig) -> anyhow::Result<RunningGateway> {
        register_model_providers()?;
        configure_stock_plugins(&mut config);
        mercury_gateway_core::Gateway::start(config).await
    }
}

/// A shared listener with the bundled stock messaging adapters available to each profile.
pub struct GatewayHost(mercury_gateway_core::GatewayHost);

impl GatewayHost {
    pub async fn bind(bind: SocketAddr) -> anyhow::Result<Self> {
        register_model_providers()?;
        Ok(Self(mercury_gateway_core::GatewayHost::bind(bind).await?))
    }

    pub fn address(&self) -> SocketAddr {
        self.0.address()
    }

    pub async fn start_profile(
        &self,
        mut config: GatewayConfig,
    ) -> anyhow::Result<owner::OwnerConnection> {
        configure_stock_plugins(&mut config);
        self.0.start_profile(config).await
    }

    pub async fn stop_profile(&self, home: &Path) -> anyhow::Result<bool> {
        self.0.stop_profile(home).await
    }

    pub async fn shutdown(self) -> anyhow::Result<()> {
        self.0.shutdown().await
    }
}

pub mod owner {
    pub use mercury_gateway_core::owner::{
        OwnerConnection, ScopedSessionTicket, default_dir, discover, dispatch_role,
        ensure_configured, ensure_local, profile_id,
    };

    #[cfg(any(feature = "openai-server", test))]
    fn take_openai_server(
        args: &mut std::iter::Peekable<impl Iterator<Item = String>>,
    ) -> anyhow::Result<bool> {
        if args.next_if_eq("--openai-server").is_none() {
            return Ok(false);
        }
        anyhow::ensure!(
            args.peek().is_none_or(|arg| arg.starts_with('-')),
            "Use a single profile listener"
        );
        Ok(true)
    }

    #[test]
    fn openai_server_selects_only_a_single_profile_and_preserves_listener_options() {
        let mut plain = ["--port", "0"].map(str::to_owned).into_iter().peekable();
        assert!(!take_openai_server(&mut plain).unwrap());
        assert_eq!(plain.collect::<Vec<_>>(), ["--port", "0"]);

        let mut selected = ["--openai-server", "--port", "0"]
            .map(str::to_owned)
            .into_iter()
            .peekable();
        assert!(take_openai_server(&mut selected).unwrap());
        assert_eq!(selected.collect::<Vec<_>>(), ["--port", "0"]);

        let mut host = ["--openai-server", "host"]
            .map(str::to_owned)
            .into_iter()
            .peekable();
        assert_eq!(
            take_openai_server(&mut host).unwrap_err().to_string(),
            "Use a single profile listener"
        );
    }

    #[cfg(feature = "openai-server")]
    #[tokio::test]
    async fn openai_server_routes_the_version_flag_without_opening_a_listener() {
        serve(["--openai-server", "--version"].map(str::to_owned))
            .await
            .unwrap();
    }

    pub async fn serve(args: impl IntoIterator<Item = String>) -> anyhow::Result<()> {
        super::register_model_providers()?;
        #[cfg(feature = "openai-server")]
        let mut args = args.into_iter().peekable();
        #[cfg(feature = "openai-server")]
        if take_openai_server(&mut args)? {
            return mercury_gateway_core::owner::serve(args, |config| {
                super::configure_stock_plugins(config);
                config.inbound_adapter = Some(mercury_openai_plugin::adapter());
            })
            .await;
        }
        #[cfg(feature = "timeline")]
        let args = {
            let args: Vec<_> = args.into_iter().collect();
            if super::timeline::handle(&args, |line| println!("{line}")).await? {
                return Ok(());
            }
            args
        };
        mercury_gateway_core::owner::serve(args, super::configure_stock_plugins).await
    }

    /// Write an operator failure to stderr, leaving other errors to the launcher.
    pub fn report_operator_error(error: &anyhow::Error) -> bool {
        let Some(report) = mercury_gateway_core::owner::operator_error_json(error) else {
            return false;
        };
        eprintln!("{report}");
        true
    }
}

/// Run a packaged gateway, reporting operator failures as JSON on stderr.
pub fn run() -> anyhow::Result<ExitCode> {
    register_model_providers()?;
    if let Some(code) = owner::dispatch_role() {
        std::process::exit(code);
    }
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "gateway") {
        args.next();
    }
    match tokio::runtime::Runtime::new()?.block_on(owner::serve(args)) {
        Ok(()) => Ok(ExitCode::SUCCESS),
        Err(error) if owner::report_operator_error(&error) => Ok(ExitCode::FAILURE),
        Err(error) => Err(error),
    }
}

#[cfg(any(feature = "timeline", test))]
#[path = "bundled/timeline.rs"]
mod timeline;
