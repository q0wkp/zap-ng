use anyhow::Result;
use warp_core::channel::{Channel, ChannelConfig, ChannelState};
use warp_core::AppId;

fn main() -> Result<()> {
    ChannelState::set(ChannelState::new(
        Channel::Integration,
        ChannelConfig {
            app_id: AppId::new("dev", "q0wkp", "ZapNG-Integration"),
            logfile_name: "zap-ng-integration.log".into(),
            autoupdate_config: None,
            mcp_static_config: None,
        },
    ));

    warp::run()
}
