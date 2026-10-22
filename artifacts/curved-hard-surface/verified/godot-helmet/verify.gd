extends SceneTree
# Executed only in the isolated generated project by verify-godot.py.
var failures: Array[String] = []
var checked_frames := 0
var checked_points := 0
var checked_rays := 0
var checked_collider_bounds := 0
var collider_nodes: Dictionary = {}
var collider_points: Dictionary = {}
var import_policy: Dictionary = {}
const TOLERANCE := 0.0001

func fail(message: String) -> void:
    failures.append(message)
    push_error(message)

func vector(value: Array) -> Vector3:
    return Vector3(float(value[0]), float(value[1]), float(value[2]))

func frame_basis(rows: Array) -> Basis:
    return Basis(Vector3(rows[0][0], rows[1][0], rows[2][0]), Vector3(rows[0][1], rows[1][1], rows[2][1]), Vector3(rows[0][2], rows[1][2], rows[2][2]))

func exact_node(node: Node, wanted: String) -> Node:
    if str(node.name) == wanted:
        return node
    for child_node in node.get_children():
        var found := exact_node(child_node, wanted)
        if found != null:
            return found
    return null

func _initialize() -> void:
    call_deferred("verify")

func verify() -> void:
    var expected = JSON.parse_string(FileAccess.get_file_as_string("res://expectations.json"))
    if expected == null:
        fail("Cannot read expectations")
        finish({})
        return
    import_policy = expected.get("verification_import_policy", {})
    var packed = load("res://asset.glb") as PackedScene
    if packed == null:
        fail("GLB did not import as PackedScene")
        finish({})
        return
    var scene := packed.instantiate()
    root.add_child(scene)
    await process_frame
    var players := scene.find_children("*", "AnimationPlayer", true, false)
    if players.is_empty():
        fail("Imported GLB has no AnimationPlayer")
        finish({})
        return
    for attachment in expected.get("colliders", []):
        var attached := exact_node(scene, str(attachment.instance)) as Node3D
        if attached == null:
            fail("Missing attached collider instance: " + str(attachment.instance))
            continue
        var body := StaticBody3D.new()
        body.name = str(attachment.name)
        body.set_meta("geometry_collider", str(attachment.name))
        attached.add_child(body)
        var shape_node := CollisionShape3D.new()
        var shape := ConvexPolygonShape3D.new()
        var points := PackedVector3Array()
        for point in attachment.points:
            points.append(vector(point))
        shape.points = points
        shape_node.shape = shape
        shape_node.transform = Transform3D(frame_basis(attachment.frame.rotation), vector(attachment.frame.translation))
        body.add_child(shape_node)
        collider_nodes[str(attachment.name)] = shape_node
        collider_points[str(attachment.name)] = points
    var player := players[0] as AnimationPlayer
    player.callback_mode_process = AnimationMixer.ANIMATION_CALLBACK_MODE_PROCESS_MANUAL
    for animation_name in player.get_animation_list():
        var animation := player.get_animation(animation_name)
        for track in range(animation.get_track_count()):
            var keys: Array = []
            for key in range(animation.track_get_key_count(track)):
                keys.append([animation.track_get_key_time(track, key), str(animation.track_get_key_value(track, key))])
            print("IMPORTED_TRACK ", animation_name, " ", animation.track_get_path(track), " ", animation.track_get_interpolation_type(track), " ", keys)

    # Kernel Z-up to glTF/Godot Y-up, identical to the single exported root rotation.
    var conversion := Basis(Vector3.RIGHT, -PI / 2.0)
    for sample in expected.samples:
        var clip := str(sample.clip)
        if not player.has_animation(clip):
            fail("Missing animation: " + clip + " available=" + str(player.get_animation_list()))
            continue
        player.play(clip)
        player.seek(float(sample.time), true)
        player.advance(0.0)
        for shape_node in collider_nodes.values():
            (shape_node.get_parent() as StaticBody3D).force_update_transform()
        # Synchronize moved static attachments with the real physics space.
        await physics_frame
        await physics_frame
        for collider_name in sample.get("collider_bounds", {}):
            if not collider_nodes.has(collider_name):
                fail("Missing collider: " + collider_name)
                continue
            var shape_node: CollisionShape3D = collider_nodes[collider_name]
            var low := Vector3(INF, INF, INF)
            var high := Vector3(-INF, -INF, -INF)
            for point in collider_points[collider_name]:
                var kernel_point: Vector3 = conversion.inverse() * (shape_node.global_transform * point)
                low = low.min(kernel_point)
                high = high.max(kernel_point)
            var wanted: Dictionary = sample.collider_bounds[collider_name]
            if low.distance_to(vector(wanted.min)) > TOLERANCE or high.distance_to(vector(wanted.max)) > TOLERANCE:
                fail("Attached collider bounds mismatch %s t=%s" % [collider_name, sample.time])
            checked_collider_bounds += 1
        for ray in sample.get("rays", []):
            var start: Vector3 = conversion * vector(ray.origin)
            var direction: Vector3 = conversion * vector(ray.direction).normalized()
            var end: Vector3 = start + direction * float(ray.get("max_distance", 100.0))
            var query := PhysicsRayQueryParameters3D.create(start, end)
            var world := (scene as Node3D).get_world_3d()
            var result := world.direct_space_state.intersect_ray(query)
            var hit = null if result.is_empty() else result.collider.get_meta("geometry_collider", "unknown")
            if hit != ray.hit:
                for shape in collider_nodes.values():
                    var body: StaticBody3D = shape.get_parent()
                    print("PHYSICS_DIAGNOSTIC", sample.time, " ray ", start, " -> ", end, " scene ", body.global_transform, " server ", PhysicsServer3D.body_get_state(body.get_rid(), PhysicsServer3D.BODY_STATE_TRANSFORM))
                fail("Physics ray mismatch t=%s got=%s expected=%s" % [sample.time, hit, ray.hit])
            checked_rays += 1
        for instance_name in sample.instances:
            var node := exact_node(scene, str(instance_name)) as Node3D
            if node == null:
                fail("Missing instance: " + str(instance_name))
                continue
            var wanted: Dictionary = sample.instances[instance_name]
            var origin := conversion * vector(wanted.translation)
            var basis := conversion * frame_basis(wanted.rotation)
            var actual := node.global_transform
            if not actual.is_finite():
                fail("Nonfinite imported transform: " + str(instance_name))
            if actual.origin.distance_to(origin) > TOLERANCE:
                fail("Position mismatch %s t=%s actual=%s expected=%s" % [instance_name, sample.time, actual.origin, origin])
            for axis in range(3):
                if actual.basis[axis].distance_to(basis[axis]) > TOLERANCE:
                    fail("Rotation mismatch %s t=%s axis=%s" % [instance_name, sample.time, axis])
            checked_frames += 1
        for point in sample.get("points", []):
            var node := exact_node(scene, str(point.instance)) as Node3D
            if node == null:
                fail("Missing point instance: " + str(point.instance))
                continue
            var actual: Vector3 = node.global_transform * vector(point.local)
            var wanted: Vector3 = conversion * vector(point.world)
            if actual.distance_to(wanted) > TOLERANCE:
                fail("Pivot point mismatch t=%s actual=%s expected=%s" % [sample.time, actual, wanted])
            checked_points += 1
    finish({"godot_version": Engine.get_version_info(), "animations": player.get_animation_list(), "checked_frames": checked_frames, "checked_points": checked_points, "checked_rays": checked_rays, "checked_collider_bounds": checked_collider_bounds, "tolerance": TOLERANCE})

func finish(details: Dictionary) -> void:
    if checked_frames == 0:
        fail("No imported instance frames were checked")
    details["import_policy"] = import_policy
    details["passed"] = failures.is_empty()
    details["failures"] = failures
    var file := FileAccess.open("res://report.json", FileAccess.WRITE)
    file.store_string(JSON.stringify(details, "  "))
    print(JSON.stringify(details))
    quit(0 if failures.is_empty() else 1)
