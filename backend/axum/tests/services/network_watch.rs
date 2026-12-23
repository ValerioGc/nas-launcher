use super::*;

const IPV4_HEADER: &str =
    "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";

#[test]
fn warns_after_two_failed_rounds_and_says_when_it_is_back() {
    let mut watch = Watch::default();
    assert_eq!(watch.observe(Link::NoRouter, 1_000), None);
    assert_eq!(
        watch.observe(Link::NoRouter, 121_000),
        Some(Event::Lost(Link::NoRouter))
    );
    assert_eq!(watch.observe(Link::NoRouter, 241_000), None, "once");
    assert_eq!(
        watch.observe(Link::NoInternet, 361_000),
        Some(Event::Lost(Link::NoInternet)),
        "the router came back, the internet did not"
    );
    assert_eq!(
        watch.observe(Link::Online, 481_000),
        Some(Event::Restored { since: 1_000 })
    );
    assert_eq!(watch.observe(Link::Online, 601_000), None);
}

#[test]
fn a_short_outage_makes_no_notice() {
    let mut watch = Watch::default();
    assert_eq!(watch.observe(Link::NoRouter, 0), None);
    assert_eq!(watch.observe(Link::Online, 120_000), None);
    assert_eq!(
        watch.observe(Link::NoInternet, 240_000),
        None,
        "counts from one"
    );
}

#[test]
fn a_router_is_a_default_route_with_a_gateway() {
    let through_router = format!(
        "{IPV4_HEADER}enp0s8\t00000000\t0101A8C0\t0003\t0\t0\t1002\t00000000\t0\t0\t0\n\
         enp0s8\t0001A8C0\t00000000\t0001\t0\t0\t1002\t00FFFFFF\t0\t0\t0\n"
    );
    assert!(has_router(&through_router, ""));

    let link_local = format!(
        "{IPV4_HEADER}enp0s8\t00000000\t00000000\t0001\t0\t0\t1002\t00000000\t0\t0\t0\n\
         enp0s8\t0000FEA9\t00000000\t0001\t0\t0\t1002\t0000FFFF\t0\t0\t0\n"
    );
    assert!(!has_router(&link_local, ""), "the default route of 169.254");
    assert!(!has_router(IPV4_HEADER, ""));
}

#[test]
fn an_ipv6_default_route_through_a_router_counts_too() {
    let zero = "0".repeat(32);
    let router = format!(
        "{zero} 00 {zero} 00 fe800000000000009a3fa4fffea6d3b6 00000400 00000001 00000000 00000003 enp0s8\n"
    );
    assert!(has_router("", &router));
    let loopback = format!("{zero} 00 {zero} 00 {zero} ffffffff 00000001 00000000 00200200 lo\n");
    assert!(!has_router("", &loopback));
}

#[test]
fn the_notices_name_the_outage_and_its_length() {
    let (notice, tone) = notice_for(Event::Lost(Link::NoRouter), 0);
    assert_eq!(notice.key, "networkNoRouter");
    assert_eq!(tone, Tone::Warning);

    let (notice, tone) = notice_for(Event::Lost(Link::NoInternet), 0);
    assert_eq!(notice.key, "networkNoInternet");
    assert_eq!(tone, Tone::Warning);

    let (notice, tone) = notice_for(Event::Restored { since: 60_000 }, 13 * 60_000 + 30_000);
    assert_eq!(notice.key, "networkRestored");
    assert_eq!(tone, Tone::Info);
    assert_eq!(notice.params["downAt"], "60000");
    assert_eq!(notice.params["minutes"], "13");
}

#[test]
fn the_forge_is_reached_on_the_port_of_its_address() {
    assert_eq!(
        forge::endpoint(crate::services::packages::catalogue::Provider::Gitlab),
        Some(("gitlab.com".to_owned(), 443))
    );
}
