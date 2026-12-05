use crate::{AccessStatus, OpenControl, Result};

pub(in crate::access::host) fn access(
    interactive: bool,
    control: &OpenControl,
) -> Result<AccessStatus> {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSBundle, NSProcessInfo};
        if NSProcessInfo::processInfo()
            .operatingSystemVersion()
            .majorVersion
            < 15
            || !NSBundle::mainBundle()
                .bundlePath()
                .to_string()
                .ends_with(".app")
        {
            return Ok(AccessStatus::Unsupported);
        }
    }

    outcome(
        super::has_usage("NSLocalNetworkUsageDescription"),
        interactive,
        || allblue_pal::apple_local_network::probe(|| control.remaining().map(|_| ())),
    )
}

fn outcome(
    configured: bool,
    interactive: bool,
    probe: impl FnOnce() -> Result<bool>,
) -> Result<AccessStatus> {
    Ok(if !configured {
        AccessStatus::MissingConfiguration
    } else if !interactive || probe()? {
        AccessStatus::RequiresOperation
    } else {
        AccessStatus::Unavailable
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_configured_interactive_request_probes() -> Result<()> {
        assert_eq!(
            outcome(false, true, || panic!("missing usage description"))?,
            AccessStatus::MissingConfiguration
        );
        assert_eq!(
            outcome(true, false, || panic!("status must be silent"))?,
            AccessStatus::RequiresOperation
        );
        assert_eq!(
            outcome(true, true, || Ok(false))?,
            AccessStatus::Unavailable
        );
        assert_eq!(
            outcome(true, true, || Ok(true))?,
            AccessStatus::RequiresOperation
        );
        Ok(())
    }
}
