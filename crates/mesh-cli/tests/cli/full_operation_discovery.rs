use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
#[test]
fn reference_full_operation_reuse_keeps_wire_errors_compact_and_read_only_state() {
    let mut c = Client::reference();
    let before = ok(&mut c, json!({"command":"inspect","detail":"compact"}));
    let names = [
        "append_profile",
        "extrude_profile",
        "transform",
        "inset",
        "extrude",
        "game_surface",
        "define_arc",
        "curve_repeat_resource",
        "boolean",
    ];
    let compact = names
        .iter()
        .map(|name| {
            ok(
                &mut c,
                json!({"command":"describe_operation","operation":name,"detail":"compact"}),
            )
        })
        .collect::<Vec<_>>();
    let unknown = c.send(json!({"command":"describe_operation","operation":"not_an_operation"}));
    assert_eq!(unknown["ok"], false);
    assert_eq!(unknown["diagnostic"]["code"], "unknown_operation");
    let full = names
        .iter()
        .map(|name| {
            ok(
                &mut c,
                json!({"command":"describe_operation","operation":name}),
            )
        })
        .collect::<Vec<_>>();
    for (i, name) in names.iter().enumerate() {
        assert_eq!(
            ok(
                &mut c,
                json!({"command":"describe_operation","operation":name,"detail":"full"})
            ),
            full[i]
        );
        assert_eq!(
            ok(
                &mut c,
                json!({"command":"describe_operation","operation":name,"detail":"compact"})
            ),
            compact[i]
        );
    }
    assert_eq!(
        c.send(json!({"command":"describe_operation","operation":"not_an_operation"})),
        unknown
    );
    assert_eq!(
        ok(&mut c, json!({"command":"inspect","detail":"compact"})),
        before
    );
    let mut asset = Client::reference();
    ok(
        &mut asset,
        json!({"command":"asset_begin","expected_revision":0}),
    );
    for (i, name) in names.iter().enumerate() {
        let result = ok(
            &mut asset,
            json!({"command":"describe_operation","operation":name}),
        );
        for form in [
            "operation",
            "selection_operation",
            "program_edit",
            "program_action",
        ] {
            assert_eq!(
                result["schemas"][form], full[i]["schemas"][form],
                "{name} {form}"
            );
        }
        assert!(result["asset_scope"].is_object());
    }
}
