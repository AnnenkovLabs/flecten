use fl_computers::way_kind;
use fl_proto_services::computers::ComputerRouteKind;

#[test]
fn an_address_is_sorted_by_its_network() {
    let kinds = [
        ("http://127.0.0.1:1", ComputerRouteKind::Local),
        ("http://192.168.1.4:8", ComputerRouteKind::Lan),
        ("https://box.tail1234.ts.net", ComputerRouteKind::Tailscale),
        ("https://example.com", ComputerRouteKind::Internet),
        // Plain http is not accepted outside a local network.
        ("http://example.com", ComputerRouteKind::Internet),
    ];
    for (url, kind) in kinds {
        assert_eq!(way_kind(url), kind, "{url}");
    }
}
