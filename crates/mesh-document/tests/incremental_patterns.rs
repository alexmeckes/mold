//! Warm prototype-pattern edits retain source proofs and match full regeneration.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh, subassemblies::PathSegment};
use serde_json::{Value, json};

#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "incremental-patterns-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn frame(x: f64) -> Value {
    json!({"translation":[x,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn lit(value: f64) -> Value {
    json!({"kind":"literal","value":value})
}
fn control(name: &str) -> Value {
    json!({"kind":"reference","name":name})
}
fn command(value: Value) -> Command {
    serde_json::from_value(value).unwrap()
}
fn update(values: Value) -> Command {
    command(json!({"command":"set_asset_parameters","values":values}))
}
fn target() -> Value {
    json!({"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6})
}
fn pattern(kind: &str) -> Value {
    let shape = match kind {
        "linear" => {
            json!({"kind":"linear","count":control("count"),"spacing":[control("spacing"),lit(0.),lit(0.)]})
        }
        "grid" => {
            json!({"kind":"grid","counts":[control("count"),control("columns")],"spacing":[[control("spacing"),lit(0.),lit(0.)],[lit(0.),lit(3.),lit(0.)]]})
        }
        "radial" => {
            json!({"kind":"radial","count":control("count"),"pivot":[0,0,0],"axis":[0,0,1],"angle_step":control("angle")})
        }
        "path" => {
            json!({"kind":"path","resource":{"part":"host","name":"route","kind":"path"},"distribution":{"kind":"count","count":control("count")},"start_margin":control("margin"),"end_margin":lit(0.5),"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":control("angle")})
        }
        "closed_path" => {
            json!({"kind":"closed_path","resource":{"part":"host","name":"oval","kind":"curve"},"distribution":{"kind":"count","count":control("count")},"offset":control("offset"),"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":control("angle"),"seam":{"kind":"distribute"}})
        }
        "surface" => {
            json!({"kind":"surface","target":{"part":"host","target":target(),"frame":frame(10.)},"samples":[[0.2000000000009,0.3,3],[-0.4,0.3,3]],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":4,"normal_policy":"hit_triangle","ambiguity":"reject","anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_forward":[1,0,0],"normal_offset":control("offset"),"roll":control("angle")})
        }
        _ => unreachable!(),
    };
    let x = if kind == "radial" {
        json!({"kind":"add","left":lit(2.),"right":control("shift")})
    } else {
        control("shift")
    };
    json!({"name":"copies","part":"unit","base_frame":frame(0.),"translation":[x,lit(0.),lit(0.)],"pattern":shape,"tolerance":1e-6})
}
fn setup(kind: &str) -> AssetDocument {
    let mut asset = AssetDocument::new().unwrap();
    // Sampled frames need local group copies so their authored precision budget
    // also holds after hierarchy composition. Large-root rejection is tested below.
    let (service, row, step) = if matches!(kind, "path" | "closed_path" | "surface") {
        (0., 1., 1.)
    } else {
        (30., 100., 10.)
    };
    let commands = json!([
        {"command":"define_part","name":"host","program":{"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.}},"steps":[
            {"name":"route","action":{"kind":"define_path","points":[[0,0,0],[2,0,0],[2,2,0]]}},
            {"name":"oval","action":{"kind":"define_closed_curve","spans":[
                {"control_points":[[2,0,0],[2,0.5,0],[1,1,0],[0,1,0]],"segments":4},
                {"control_points":[[0,1,0],[-1,1,0],[-2,0.5,0],[-2,0,0]],"segments":4},
                {"control_points":[[-2,0,0],[-2,-0.5,0],[-1,-1,0],[0,-1,0]],"segments":4},
                {"control_points":[[0,-1,0],[1,-1,0],[2,-0.5,0],[2,0,0]],"segments":4}]}},
            {"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}
        ]}},
        {"command":"define_part","name":"unit","sockets":{"mount":frame(0.),"tip":frame(1.)},"program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.125,0.125,0.125]}}]}},
        {"command":"set_instances","instances":[{"name":"anchor","part":"host","placement":{"kind":"frame","frame":frame(-20.)}}]},
        {"command":"set_parametric","definition":{
            "parameters":{"count":{"value":2.,"min":0.,"max":2048.},"columns":{"value":2.,"min":0.,"max":2048.},"spacing":{"value":2.,"min":-100.,"max":100.},"angle":{"value":0.,"min":-10.,"max":10.},"margin":{"value":0.5,"min":0.,"max":10.},"offset":{"value":0.,"min":-10.,"max":10.},"shift":{"value":0.,"min":-100.,"max":100.},"move":{"value":-20.,"min":-100.,"max":100.},"source":{"value":0.,"min":-10.,"max":10.},"rows":{"value":2.,"min":0.,"max":10.},"width":{"value":2.,"min":1.,"max":4.},"denominator":{"value":1.,"min":0.,"max":2.}},
            "derived":{"guard":{"kind":"divide","left":lit(1.),"right":control("denominator")}},
            "bindings":[{"kind":"part_parameter","part":"host","parameter":"width","value":control("width")},{"kind":"instance_translation","instance":"anchor","value":[control("move"),lit(0.),lit(0.)],"tolerance":1e-6},{"kind":"socket_translation","part":"unit","socket":"mount","value":[control("source"),lit(0.),lit(0.)],"tolerance":1e-6}]
        }},
        {"command":"set_patterns","patterns":[pattern(kind),{"name":"spares","part":"unit","base_frame":frame(-50.),"pattern":{"kind":"linear","count":lit(2.),"spacing":[lit(1.),lit(0.),lit(0.)]},"tolerance":1e-6}]},
        {"command":"set_groups","groups":[{"name":"module","origin":frame(0.),"sockets":{"mount":frame(0.)},"members":[{"kind":"pattern","name":"copies"}],"tolerance":1e-6}]},
        {"command":"set_group_instances","instances":[{"name":"service","group":"module","placement":{"kind":"frame","frame":frame(service)}}]},
        {"command":"set_group_patterns","patterns":[{"name":"row","group":"module","base_frame":frame(row),"pattern":{"kind":"linear","count":control("rows"),"spacing":[lit(step),lit(0.),lit(0.)]},"tolerance":1e-6}]}
    ]);
    asset
        .apply(
            0,
            "setup",
            serde_json::from_value(commands).unwrap(),
            &mut Reference::default(),
        )
        .unwrap();
    asset
}
fn reopen(asset: &AssetDocument) -> AssetDocument {
    AssetDocument::from_json(&asset.to_json().unwrap()).unwrap()
}
fn full_commands(asset: &AssetDocument, edits: &[Command]) -> Vec<Command> {
    // An identical group command deliberately forces the complete route.
    let mut commands = vec![Command::SetGroups {
        groups: asset.inspect().groups,
    }];
    commands.extend_from_slice(edits);
    commands
}
fn assert_parity(
    asset: &mut AssetDocument,
    full: &mut AssetDocument,
    edits: Vec<Command>,
    id: &str,
) -> usize {
    asset.resolve_hierarchy().unwrap();
    full.resolve_hierarchy().unwrap();
    let revision = asset.revision();
    let native = asset.to_json().unwrap();
    let mut executor = Reference::default();
    let fast = asset.preview(revision, edits.clone(), &mut executor);
    let complete = full.preview(
        revision,
        full_commands(full, &edits),
        &mut Reference::default(),
    );
    assert!(
        fast.valid && complete.valid,
        "{id}: {:?} / {:?}",
        fast.diagnostic,
        complete.diagnostic
    );
    assert_eq!(
        serde_json::to_value(&fast).unwrap(),
        serde_json::to_value(&complete).unwrap(),
        "{id}"
    );
    assert_eq!(asset.to_json().unwrap(), native, "private preview");
    asset
        .apply(revision, id, edits.clone(), &mut executor)
        .unwrap();
    full.apply(
        revision,
        id,
        full_commands(full, &edits),
        &mut Reference::default(),
    )
    .unwrap();
    assert_eq!(
        asset.resolve_hierarchy().unwrap(),
        full.resolve_hierarchy().unwrap(),
        "{id}"
    );
    assert_eq!(
        serde_json::to_value(asset.inspect()).unwrap(),
        serde_json::to_value(full.inspect()).unwrap(),
        "{id}"
    );
    executor.calls
}
fn assert_rejection(asset: &mut AssetDocument, edits: Vec<Command>, diagnostic: &str) {
    asset.resolve_hierarchy().unwrap();
    let full = reopen(asset);
    full.resolve_hierarchy().unwrap();
    let native = asset.to_json().unwrap();
    let revision = asset.revision();
    let fast = asset.preview(revision, edits.clone(), &mut Reference::default());
    let complete = full.preview(
        revision,
        full_commands(&full, &edits),
        &mut Reference::default(),
    );
    assert!(!fast.valid && !complete.valid);
    assert_eq!(
        serde_json::to_value(&fast.diagnostic).unwrap(),
        serde_json::to_value(&complete.diagnostic).unwrap()
    );
    let message = fast.diagnostic.unwrap().message;
    assert!(message.contains(diagnostic), "{message}");
    assert!(
        asset
            .apply(revision, "rejected", edits, &mut Reference::default())
            .is_err()
    );
    assert_eq!(asset.to_json().unwrap(), native);
}
fn position(asset: &AssetDocument, name: &str) -> [f32; 3] {
    // Group-consumed prototypes have structured flattened hierarchy names.
    // Resolve the retained ordinary definitions to inspect their own frames.
    mesh_model::assembly::resolve_parts(asset.resolve().unwrap().parts, &asset.inspect().instances)
        .unwrap()
        .instances
        .iter()
        .find(|i| i.name == name)
        .unwrap()
        .frame
        .translation
}

#[test]
fn linear_grid_radial_controls_preserve_source_aliases_and_stable_members() {
    for kind in ["linear", "grid", "radial"] {
        let mut asset = setup(kind);
        let mut full = reopen(&asset);
        let sources: Vec<_> = ["host", "unit"]
            .into_iter()
            .map(|name| {
                (
                    name,
                    asset.part(name).unwrap() as *const _,
                    asset.part(name).unwrap().to_json().unwrap(),
                )
            })
            .collect();
        let before = asset.resolve_hierarchy().unwrap();
        let identities =
            serde_json::to_value(asset.inspect_subassemblies(1).unwrap().part_sources).unwrap();
        for (index, values) in [
            json!({"spacing":3.,"angle":std::f64::consts::FRAC_PI_2}),
            json!({"count":3.,"columns":3.}),
            json!({"count":0.}),
            json!({"count":2.,"columns":2.}),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                assert_parity(
                    &mut asset,
                    &mut full,
                    vec![update(values)],
                    &format!("{kind}{index}")
                ),
                0
            );
            let inspect = asset.inspect();
            let members: Vec<_> = inspect
                .pattern_membership
                .iter()
                .filter(|(_, member)| member.pattern == "copies")
                .collect();
            let expected = if index == 2 {
                0
            } else if kind == "grid" {
                if index == 1 { 9 } else { 4 }
            } else if index == 1 {
                3
            } else {
                2
            };
            assert_eq!(members.len(), expected);
            for (name, member) in members {
                let index = member
                    .index
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                assert_eq!(name, &format!("copies[{index}]"));
            }
            let after = asset.resolve_hierarchy().unwrap();
            for old in before.nodes.iter().filter(|node| {
                node.instance
                    .as_deref()
                    .is_some_and(|n| n == "anchor" || n.starts_with("spares["))
            }) {
                assert_eq!(
                    Some(old),
                    after.nodes.iter().find(|node| node.path == old.path)
                );
            }
        }
        if kind == "linear" {
            assert_eq!(position(&asset, "copies[1]"), [3., 0., 0.]);
        }
        if kind == "grid" {
            assert_eq!(position(&asset, "copies[1,1]"), [3., 3., 0.]);
        }
        if kind == "radial" {
            let p = position(&asset, "copies[1]");
            assert!(p[0].abs() < 1e-6);
            assert_eq!(p[1], 2.);
        }
        assert_eq!(
            serde_json::to_value(
                asset
                    .inspect_subassemblies(asset.revision())
                    .unwrap()
                    .part_sources
            )
            .unwrap(),
            identities
        );
        for (name, pointer, native) in sources {
            assert_eq!(asset.part(name).unwrap() as *const _, pointer);
            assert_eq!(asset.part(name).unwrap().to_json().unwrap(), native);
        }
    }
}

#[test]
fn path_and_closed_controls_recompute_reports_and_spacing_membership() {
    for kind in ["path", "closed_path"] {
        let mut asset = setup(kind);
        let mut full = reopen(&asset);
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(
                    json!({"count":4.,"margin":0.75,"offset":0.5,"angle":0.25})
                )],
                "stations"
            ),
            0
        );
        if kind == "path" {
            let report = asset
                .inspect_path_pattern(asset.revision(), "copies")
                .unwrap();
            assert_eq!(report.stations.len(), 4);
            assert_eq!(report.stations[0].position, [0.75, 0., 0.]);
            assert_eq!(report.length, 4.);
        } else {
            let report = asset
                .inspect_closed_path_pattern(asset.revision(), "copies")
                .unwrap();
            assert_eq!(report.stations.len(), 4);
            assert_eq!(report.source_document_id, asset.part("host").unwrap().id());
        }
        let mut patterns = serde_json::to_value(asset.inspect().patterns).unwrap();
        patterns[0]["pattern"]["distribution"] = if kind == "path" {
            json!({"kind":"spacing","spacing":control("spacing")})
        } else {
            json!({"kind":"spacing","spacing":control("spacing"),"closing_gap":"keep_spacing"})
        };
        // Changing the recipe takes the complete route; the following parameter
        // edits exercise warm reuse of both spacing distribution forms.
        let edits = vec![command(
            json!({"command":"set_patterns","patterns":patterns}),
        )];
        assert_parity(&mut asset, &mut full, edits, "spacing-definition");
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(json!({"spacing":1.25,"offset":-0.25,"angle":0.5}))],
                "spacing-controls"
            ),
            0
        );
    }
}

#[test]
fn surface_controls_mix_with_bindings_and_group_controls_without_source_edits() {
    let mut asset = setup("surface");
    let mut full = reopen(&asset);
    let source = asset.part("host").unwrap().to_json().unwrap();
    let unit = asset.part("unit").unwrap() as *const _;
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut full,
            vec![update(
                json!({"offset":0.5,"angle":0.25,"move":-15.,"source":0.25,"rows":3.})
            )],
            "mixed"
        ),
        0
    );
    let report = asset
        .inspect_surface_pattern(asset.revision(), "copies")
        .unwrap();
    assert_eq!(report.samples.len(), 2);
    assert_eq!(position(&asset, "copies[0]")[2], 1.5);
    assert_eq!(position(&asset, "anchor"), [-15., 0., 0.]);
    assert_eq!(
        asset.resolve().unwrap().parts["unit"].sockets["mount"].translation,
        [0.25, 0., 0.]
    );
    assert_eq!(asset.part("unit").unwrap() as *const _, unit);
    assert_eq!(asset.part("host").unwrap().to_json().unwrap(), source);
    assert_eq!(asset.inspect().authored_instances.len(), 1);
    assert_eq!(asset.inspect().instances.len(), 5);
}

#[test]
fn generated_target_snaps_move_in_order_and_removed_target_rejects_atomically() {
    let mut asset = setup("linear");
    let mut instances = serde_json::to_value(asset.inspect().authored_instances).unwrap();
    instances.as_array_mut().unwrap().extend([
        json!({"name":"attached","part":"unit","placement":{"kind":"snap","target_instance":"copies[1]","target_socket":"tip","source_socket":"mount"}}),
        json!({"name":"chained","part":"unit","placement":{"kind":"snap","target_instance":"attached","target_socket":"tip","source_socket":"mount"}}),
    ]);
    let mut groups = serde_json::to_value(asset.inspect().groups).unwrap();
    groups[0]["members"].as_array_mut().unwrap().extend([
        json!({"kind":"instance","name":"attached"}),
        json!({"kind":"instance","name":"chained"}),
    ]);
    asset
        .apply(
            1,
            "snaps",
            vec![
                command(json!({"command":"set_instances","instances":instances})),
                command(json!({"command":"set_groups","groups":groups})),
            ],
            &mut Reference::default(),
        )
        .unwrap();
    let mut full = reopen(&asset);
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut full,
            vec![update(json!({"spacing":4.}))],
            "snap-motion"
        ),
        0
    );
    assert_eq!(position(&asset, "attached"), [5., 0., 0.]);
    assert_eq!(position(&asset, "chained"), [6., 0., 0.]);
    assert_rejection(&mut asset, vec![update(json!({"count":1.}))], "snap target");
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut full,
            vec![update(json!({"spacing":5.,"source":0.5}))],
            "after-rejection"
        ),
        0
    );
    assert_eq!(position(&asset, "attached"), [5.5, 0., 0.]);
    assert_eq!(position(&asset, "chained"), [6., 0., 0.]);
}

#[test]
fn authored_f64_signed_zero_precision_and_budget_failures_keep_original_diagnostics() {
    let mut asset = setup("linear");
    let mut full = reopen(&asset);
    for (index, value) in [-0.0_f64, 0.0, 1.0000000000000002].into_iter().enumerate() {
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(json!({"shift":value}))],
                &format!("bits{index}")
            ),
            0
        );
        assert_eq!(
            asset.inspect().evaluated_parameters["shift"].to_bits(),
            value.to_bits()
        );
    }
    for (values, message) in [
        (json!({"shift":f64::MIN_POSITIVE}), "conversion"),
        (json!({"shift":50.000002}), "conversion"),
        (json!({"count":1.5}), "exact integer"),
        (json!({"count":1024.}), "budget"),
        (json!({"denominator":0.}), "nonfinite"),
        (json!({"missing":1.}), "unknown editable"),
    ] {
        assert_rejection(&mut asset, vec![update(values)], message);
    }
    let mut instances = serde_json::to_value(asset.inspect().authored_instances).unwrap();
    instances.as_array_mut().unwrap().push(
        json!({"name":"copies[3]","part":"unit","placement":{"kind":"frame","frame":frame(0.)}}),
    );
    asset
        .apply(
            asset.revision(),
            "reserved-name",
            vec![command(
                json!({"command":"set_instances","instances":instances}),
            )],
            &mut Reference::default(),
        )
        .unwrap();
    assert_rejection(&mut asset, vec![update(json!({"count":4.}))], "name");
    let mut path = setup("path");
    assert_rejection(&mut path, vec![update(json!({"margin":5.}))], "margin");
    let mut patterns = serde_json::to_value(path.inspect().patterns).unwrap();
    patterns[0]["pattern"]["resource"]["name"] = json!("missing");
    assert_rejection(
        &mut path,
        vec![
            command(json!({"command":"set_patterns","patterns":patterns})),
            update(json!({"margin":0.75})),
        ],
        "resource",
    );
    let mut patterns = serde_json::to_value(path.inspect().patterns).unwrap();
    patterns.as_array_mut().unwrap().push(json!({"name":"overflow","part":"unit","base_frame":frame(0.),"pattern":{"kind":"linear","count":control("columns"),"spacing":[lit(1.),lit(0.),lit(0.)]},"tolerance":1e-6}));
    path.apply(
        path.revision(),
        "budget-order",
        vec![command(
            json!({"command":"set_patterns","patterns":patterns}),
        )],
        &mut Reference::default(),
    )
    .unwrap();
    // Full preparation checks the non-path aggregate before sampling paths.
    assert_rejection(
        &mut path,
        vec![update(json!({"margin":5.,"columns":1024.}))],
        "budget",
    );
    for kind in ["path", "closed_path", "surface"] {
        let mut sampled = setup(kind);
        let mut instances = sampled.inspect().group_instances;
        instances[0].placement =
            serde_json::from_value(json!({"kind":"frame","frame":frame(30.)})).unwrap();
        let mut patterns = serde_json::to_value(sampled.inspect().group_patterns).unwrap();
        patterns[0]["base_frame"] = frame(100.);
        patterns[0]["pattern"]["spacing"] = json!([lit(10.), lit(0.), lit(0.)]);
        let large_roots = vec![
            Command::SetGroupInstances { instances },
            command(json!({"command":"set_group_patterns","patterns":patterns})),
        ];
        if kind == "surface" {
            // These are the original failed setup's roots, samples and tolerance.
            assert_rejection(&mut sampled, large_roots, "conversion");
        } else {
            sampled
                .apply(
                    sampled.revision(),
                    "large-roots",
                    large_roots,
                    &mut Reference::default(),
                )
                .unwrap();
            // Initial endpoint frames fit, but these unchanged sampled controls
            // correctly reject at large roots on both parameter execution routes.
            assert_rejection(
                &mut sampled,
                vec![update(
                    json!({"count":4.,"margin":0.75,"offset":0.5,"angle":0.25}),
                )],
                "conversion",
            );
        }
    }
}

#[test]
fn geometry_and_surface_socket_consumers_keep_full_regeneration_and_refresh_cache() {
    for surface_socket in [false, true] {
        let mut asset = setup("linear");
        if surface_socket {
            asset.apply(1, "surface-socket", vec![command(json!({"command":"set_surface_sockets","sockets":[{"part":"host","name":"surface","target":target(),"sample":[0.4,-0.3,3],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":4,"normal_policy":"hit_triangle","ambiguity":"reject","forward":[1,0,0],"normal_offset":control("offset"),"roll":lit(0.),"tolerance":1e-6}]}))], &mut Reference::default()).unwrap();
        }
        let mut full = reopen(&asset);
        let values = if surface_socket {
            json!({"offset":0.5,"spacing":3.})
        } else {
            json!({"width":3.,"spacing":3.})
        };
        assert_eq!(
            assert_parity(&mut asset, &mut full, vec![update(values)], "fallback"),
            if surface_socket { 0 } else { 2 }
        );
        if surface_socket {
            assert_eq!(
                asset
                    .inspect_surface_sockets(asset.revision())
                    .unwrap()
                    .sockets[0]
                    .frame
                    .translation[2],
                1.5
            );
        } else {
            assert_eq!(
                asset.inspect().parts["host"]
                    .program
                    .as_ref()
                    .unwrap()
                    .parameters["width"]
                    .value,
                3.
            );
        }
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(json!({"spacing":4.}))],
                "after-fallback"
            ),
            0
        );
    }
}

#[test]
fn native_history_preview_and_later_parameter_and_direct_group_updates_stay_current() {
    let mut asset = setup("linear");
    let before = asset.resolve_hierarchy().unwrap();
    let mut full = reopen(&asset);
    let edits = vec![update(
        json!({"spacing":3.,"count":3.,"move":-15.,"source":0.25}),
    )];
    assert_eq!(
        assert_parity(&mut asset, &mut full, edits.clone(), "patterns"),
        0
    );
    let after = asset.resolve_hierarchy().unwrap();
    let mut loaded = reopen(&asset);
    assert_eq!(loaded.resolve_hierarchy().unwrap(), after);
    let mut executor = Reference::default();
    assert!(
        loaded
            .apply(0, "patterns", edits, &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.calls, 0);
    loaded.undo(2).unwrap();
    assert_eq!(loaded.resolve_hierarchy().unwrap(), before);
    loaded.redo(3).unwrap();
    assert_eq!(loaded.resolve_hierarchy().unwrap(), after);
    let mut full = reopen(&loaded);
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![update(json!({"spacing":4.,"source":0.5}))],
            "after-history"
        ),
        0
    );
    let mut instances = loaded.inspect().group_instances;
    instances[0].placement = serde_json::from_value(json!({"kind":"snap","target_instance":"spares[1]","target_socket":"mount","source_socket":"mount"})).unwrap();
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![Command::SetGroupInstances { instances }],
            "direct-group-snap"
        ),
        0
    );
    let hierarchy = loaded.resolve_hierarchy().unwrap();
    let service = hierarchy
        .nodes
        .iter()
        .find(|node| {
            node.path
                == vec![PathSegment::Named {
                    name: "service".into(),
                }]
        })
        .unwrap();
    assert_eq!(service.world_frame.translation, [-48.5, 0., 0.]);
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![update(json!({"spacing":5.,"rows":3.}))],
            "later-pattern"
        ),
        0
    );
    let mut instances = loaded.inspect().group_instances;
    instances[0].placement =
        serde_json::from_value(json!({"kind":"frame","frame":frame(40.)})).unwrap();
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![Command::SetGroupInstances { instances }],
            "direct-group-move"
        ),
        0
    );
    assert_eq!(
        reopen(&loaded).resolve_hierarchy().unwrap(),
        loaded.resolve_hierarchy().unwrap()
    );
}
