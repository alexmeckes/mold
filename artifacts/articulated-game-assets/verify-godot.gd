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
var checked_meshes := 0
var checked_triangles := 0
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
    var player: AnimationPlayer = null if players.is_empty() else players[0] as AnimationPlayer
    if player != null:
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
        if sample.has("clip"):
            var clip := str(sample.clip)
            if player == null or not player.has_animation(clip):
                fail("Missing animation: " + clip)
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
    check_meshes(scene, expected.get("meshes", {}), conversion)
    finish({"godot_version": Engine.get_version_info(), "animations": [] if player == null else player.get_animation_list(), "checked_meshes": checked_meshes, "checked_triangles": checked_triangles, "checked_frames": checked_frames, "checked_points": checked_points, "checked_rays": checked_rays, "checked_collider_bounds": checked_collider_bounds, "tolerance": TOLERANCE})

# Optional static import checks use actual Godot surface arrays and transformed
# vertices. Expectations derive from Rust part meshes, not imported GLB arrays.
func check_meshes(scene: Node, expected: Dictionary, conversion: Basis) -> void:
    for instance_name in expected:
        var parent := exact_node(scene, str(instance_name))
        if parent == null:
            fail("Missing mesh instance owner: " + str(instance_name))
            continue
        var meshes := parent.find_children("*", "MeshInstance3D", true, false)
        if parent is MeshInstance3D:
            meshes.append(parent)
        if meshes.is_empty():
            fail("No imported mesh under " + str(instance_name))
            continue
        var low := Vector3(INF, INF, INF)
        var high := Vector3(-INF, -INF, -INF)
        var triangle_count := 0
        var material_names: Array[String] = []
        var wanted: Dictionary = expected[instance_name]
        for node in meshes:
            var instance := node as MeshInstance3D
            for surface in range(instance.mesh.get_surface_count()):
                if instance.mesh.surface_get_primitive_type(surface) != Mesh.PRIMITIVE_TRIANGLES:
                    fail("Imported surface is not triangles: " + str(instance_name))
                    continue
                var arrays := instance.mesh.surface_get_arrays(surface)
                var positions: PackedVector3Array = arrays[Mesh.ARRAY_VERTEX]
                var indices: PackedInt32Array = arrays[Mesh.ARRAY_INDEX] if arrays[Mesh.ARRAY_INDEX] != null else PackedInt32Array()
                triangle_count += (indices.size() if not indices.is_empty() else positions.size()) / 3
                for point in positions:
                    var world_point: Vector3 = conversion.inverse() * (instance.global_transform * point)
                    if not world_point.is_finite():
                        fail("Nonfinite imported mesh position: " + str(instance_name))
                    low = low.min(world_point)
                    high = high.max(world_point)
                for channel in ["uv0", "uv1", "colors"]:
                    if not wanted.get(channel, false):
                        continue
                    var slot: int = {"uv0": Mesh.ARRAY_TEX_UV, "uv1": Mesh.ARRAY_TEX_UV2, "colors": Mesh.ARRAY_COLOR}[channel]
                    if arrays[slot] == null or arrays[slot].size() != positions.size():
                        fail("Missing imported %s: %s" % [channel, instance_name])
                    else:
                        for value in arrays[slot]:
                            if channel == "colors":
                                if not is_finite(value.r) or not is_finite(value.g) or not is_finite(value.b) or not is_finite(value.a):
                                    fail("Nonfinite imported color: " + str(instance_name))
                            elif not value.is_finite():
                                fail("Nonfinite imported UV: " + str(instance_name))
                var normals: PackedVector3Array = arrays[Mesh.ARRAY_NORMAL] if arrays[Mesh.ARRAY_NORMAL] != null else PackedVector3Array()
                var tangents: PackedFloat32Array = arrays[Mesh.ARRAY_TANGENT] if arrays[Mesh.ARRAY_TANGENT] != null else PackedFloat32Array()
                if normals.size() != positions.size() or tangents.size() != 4 * positions.size():
                    fail("Missing imported shading frame: " + str(instance_name))
                else:
                    for i in range(positions.size()):
                        var tangent := Vector3(tangents[4*i], tangents[4*i+1], tangents[4*i+2])
                        if not normals[i].is_finite() or not tangent.is_finite() or abs(normals[i].length()-1.0) > TOLERANCE or abs(tangent.length()-1.0) > TOLERANCE or abs(normals[i].dot(tangent)) > TOLERANCE or abs(abs(tangents[4*i+3])-1.0) > TOLERANCE:
                            fail("Invalid imported shading frame: " + str(instance_name))
                var material := instance.get_active_material(surface)
                if material == null:
                    fail("Missing imported material: " + str(instance_name))
                elif not material_names.has(material.resource_name):
                    material_names.append(material.resource_name)
        if triangle_count != int(wanted.triangle_count):
            fail("Imported triangle count mismatch %s got=%s wanted=%s" % [instance_name, triangle_count, wanted.triangle_count])
        if wanted.has("world_bounds") and (low.distance_to(vector(wanted.world_bounds.min)) > TOLERANCE or high.distance_to(vector(wanted.world_bounds.max)) > TOLERANCE):
            fail("Imported mesh world bounds mismatch: " + str(instance_name))
        if wanted.has("material_names"):
            material_names.sort()
            var expected_names: Array = wanted.material_names.duplicate()
            expected_names.sort()
            if material_names != expected_names:
                fail("Imported material names mismatch %s got=%s wanted=%s" % [instance_name, material_names, expected_names])
        checked_meshes += 1
        checked_triangles += triangle_count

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
