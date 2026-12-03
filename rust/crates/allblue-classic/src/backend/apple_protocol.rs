use allblue_core::{Error, ErrorCode, Result};

fn permission() -> Error {
    Error::new(
        ErrorCode::Permission,
        "Declare the accessory protocol in UISupportedExternalAccessoryProtocols",
    )
}

pub(crate) fn validate(requested: Option<&str>, declared: &[String]) -> Result<()> {
    if requested == Some("") {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Empty accessory protocol",
        ));
    }
    if requested.is_some_and(|r| !declared.iter().any(|d| d == r)) {
        return Err(permission());
    }
    if declared.is_empty() {
        return Err(permission());
    }
    Ok(())
}

pub(crate) fn select_protocol<'a>(
    requested: Option<&str>,
    advertised: &'a [String],
    declared: &[String],
) -> Result<&'a str> {
    let mut matching = advertised
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty() && requested.is_none_or(|r| r == *s))
        .peekable();
    if matching.peek().is_none() {
        return Err(super::missing(
            "Accessory does not advertise the requested protocol",
        ));
    }
    matching
        .find(|s| declared.iter().any(|d| d == *s))
        .ok_or_else(permission)
}

#[cfg(target_vendor = "apple")]
pub(super) fn declared() -> Vec<String> {
    use objc2_foundation::{NSArray, NSBundle, NSString};
    let value = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("UISupportedExternalAccessoryProtocols"));
    let Some(list) = value.as_deref().and_then(|o| o.downcast_ref::<NSArray>()) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|o| o.downcast_ref::<NSString>().map(|s| s.to_string()))
        .collect()
}
