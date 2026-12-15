"""Bounded inspection of static, self-contained GLB triangle scenes; see glb-check.md."""
from collections import Counter, defaultdict
import json
import math
from pathlib import Path
import struct

MAX_BYTES = 64 * 1024 * 1024
MAX_JSON = 4 * 1024 * 1024
MAX_RECORDS = 4096
MAX_INSTANCES = 1024
MAX_DECODED = 250_000
MAX_DRAWN = 500_000


class GlbCheckError(ValueError):
    """Malformed, unsupported or over-budget GLB (bounded diagnostic text)."""


def _need(condition, message):
    if not condition:
        raise GlbCheckError(message)


def _integer(x, maximum, label):
    _need(type(x) is int and 0 <= x <= maximum, 'invalid '+label)
    return x


def _ref(items, index, label):
    _integer(index, len(items)-1, label)
    return items[index]


def _vector(value, n, label):
    _need(isinstance(value,list) and len(value)==n, 'invalid '+label)
    _need(all(type(x) in (int,float) and abs(x)<=1e30 and math.isfinite(x) for x in value), 'nonfinite or excessive '+label)
    return value


def _mul(a,b):
    c = [[math.fsum(a[i][k]*b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]
    _need(all(math.isfinite(x) and abs(x)<=1e30 for row in c for x in row), 'world transform overflow')
    return c


def _determinant(m):
    return sum(m[0][j]*(m[1][(j+1)%3]*m[2][(j+2)%3]-m[1][(j+2)%3]*m[2][(j+1)%3]) for j in range(3))


def _matrix(node):
    if 'matrix' in node:
        _need(not any(k in node for k in ('translation','rotation','scale')), 'matrix and TRS cannot coexist')
        v = _vector(node['matrix'],16,'matrix')
        m = [[v[4*j+i] for j in range(4)] for i in range(4)]
        _need(m[3]==[0,0,0,1], 'matrix must be affine')
    else:
        t = _vector(node.get('translation',[0,0,0]),3,'translation')
        s = _vector(node.get('scale',[1,1,1]),3,'scale')
        x,y,z,w = _vector(node.get('rotation',[0,0,0,1]),4,'rotation')
        _need(abs(math.hypot(x,y,z,w)-1)<=1e-6, 'rotation must be unit quaternion')
        r = [[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w)],
             [2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w)],
             [2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y)]]
        m = [[r[i][j]*s[j] for j in range(3)]+[t[i]] for i in range(3)]+[[0,0,0,1]]
    det = _determinant(m)
    _need(math.isfinite(det) and det != 0, 'singular or excessive transform')
    return m


def _bounds(points):
    return {'min':[min(p[i] for p in points) for i in range(3)], 'max':[max(p[i] for p in points) for i in range(3)]} if points else None


def _topology(triangles):
    # Exact equal position identification closes native per-corner seams only.
    ids, ts = {}, []
    for triangle in triangles:
        ts.append(tuple(ids.setdefault(p,len(ids)) for p in triangle))
    edges, links = defaultdict(list), defaultdict(list)
    seen, duplicate, degenerate = set(), 0, 0
    for points,t in zip(triangles,ts):
        key = tuple(sorted(t))
        duplicate += key in seen
        seen.add(key)
        a,b,c = points
        u,v = [b[i]-a[i] for i in range(3)], [c[i]-a[i] for i in range(3)]
        cross = [u[(i+1)%3]*v[(i+2)%3]-u[(i+2)%3]*v[(i+1)%3] for i in range(3)]
        degenerate += not any(cross)
        for a,b in zip(t,t[1:]+t[:1]):
            edges[tuple(sorted((a,b)))].append((a,b))
        for i,a in enumerate(t):
            links[a].append((t[(i+1)%3],t[(i+2)%3]))
    boundary_degree = Counter()
    for (a,b),uses in edges.items():
        if len(uses)==1:
            boundary_degree[a]+=1; boundary_degree[b]+=1
    nonvertices = 0
    for vertex,pairs in links.items():
        adj = defaultdict(list)
        for a,b in pairs:
            adj[a].append(b); adj[b].append(a)
        visited, pending = set(), [next(iter(adj))]
        while pending:
            a = pending.pop()
            if a not in visited:
                visited.add(a); pending.extend(adj[a])
        degree = [len(v) for v in adj.values()]
        boundary = boundary_degree[vertex]
        good = ((boundary==0 and all(d==2 for d in degree)) or
                (boundary==2 and degree.count(1)==2 and all(d in (1,2) for d in degree)))
        nonvertices += len(visited)!=len(adj) or not good or any(a==b for a,b in pairs)
    result = {'position_vertices':len(ids), 'triangles':len(ts),
            'boundary_edges':sum(len(u)==1 for u in edges.values()),
            'nonmanifold_edges':sum(len(u)>2 or e[0]==e[1] for e,u in edges.items()),
            'nonmanifold_vertices':nonvertices,
            'winding_conflicts':sum(len(u)==2 and u[0]==u[1] for u in edges.values()),
            'degenerate_triangles':degenerate,'duplicate_triangles':duplicate}
    result['closed'] = bool(ts) and not any(result[k] for k in ('boundary_edges','nonmanifold_edges','nonmanifold_vertices'))
    result['consistently_oriented'] = not result['winding_conflicts'] and not result['nonmanifold_edges']
    adjacency, edge_faces = defaultdict(set), defaultdict(list)
    for face,t in enumerate(ts):
        for a,b in zip(t,t[1:]+t[:1]):
            edge_faces[tuple(sorted((a,b)))].append(face)
    for uses in edge_faces.values():
        first = uses[0]
        for other in uses[1:]:
            adjacency[first].add(other); adjacency[other].add(first)
    remaining, components = set(range(len(ts))), []
    # A monotone seed scan avoids repeatedly rescanning deleted set slots.
    for seed in range(len(ts)):
        if seed not in remaining:
            continue
        remaining.remove(seed)
        component, pending = [seed], [seed]
        while pending:
            for other in adjacency[pending.pop()]:
                if other in remaining:
                    remaining.remove(other); component.append(other); pending.append(other)
        components.append(component)
    volumes = None
    if result['closed'] and result['consistently_oriented'] and not degenerate and not duplicate:
        volumes = []
        for component in components:
            origin = triangles[component[0]][0]
            terms = []
            for face in component:
                a,b,c = [tuple(p[i]-origin[i] for i in range(3)) for p in triangles[face]]
                terms.append(sum(a[i]*(b[(i+1)%3]*c[(i+2)%3]-b[(i+2)%3]*c[(i+1)%3]) for i in range(3))/6)
            volumes.append(math.fsum(terms))
    result['components'] = len(components)
    result['component_signed_volumes'] = volumes if volumes is None else volumes[:64]
    result['minimum_component_signed_volume'] = None if not volumes else min(volumes)
    result['component_volumes_truncated'] = volumes is not None and len(volumes)>64
    result['signed_volume'] = None if volumes is None else math.fsum(volumes)
    result['closed_outward'] = volumes is not None and bool(volumes) and all(v>0 for v in volumes)
    return result


def check_glb(path):
    """Inspect active static GLB scene; coordinates reported in native Z-up metres."""
    try:
        with Path(path).open('rb') as stream:
            data = stream.read(MAX_BYTES+1)
    except OSError as error:
        raise GlbCheckError('cannot read GLB') from error
    _need(20 <= len(data) <= MAX_BYTES, 'GLB byte budget/header')
    _need(struct.unpack_from('<III',data)==(0x46546c67,2,len(data)), 'invalid GLB header')
    chunks, offset = [], 12
    while offset < len(data):
        _need(offset+8<=len(data), 'truncated chunk header')
        size,kind = struct.unpack_from('<II',data,offset); offset += 8
        _need(size%4==0 and size<=len(data)-offset, 'invalid chunk bounds')
        chunks.append((kind,data[offset:offset+size])); offset += size
        _need(len(chunks)<=2, 'unsupported GLB chunks')
    _need(len(chunks)==2 and chunks[0][0]==0x4e4f534a and chunks[1][0]==0x004e4942, 'require JSON and BIN chunks')
    _need(len(chunks[0][1])<=MAX_JSON, 'JSON byte budget')
    def pairs(items):
        result = {}
        for k,v in items:
            _need(k not in result, 'duplicate JSON key')
            result[k]=v
        return result
    try:
        doc = json.loads(chunks[0][1],object_pairs_hook=pairs,parse_constant=lambda _: (_ for _ in ()).throw(GlbCheckError('nonfinite JSON')))
    except (ValueError,UnicodeError,RecursionError) as error:
        raise GlbCheckError('invalid GLB JSON') from error
    _need(isinstance(doc,dict) and isinstance(doc.get('asset'),dict) and doc['asset'].get('version')=='2.0', 'require glTF 2.0')
    pending = [doc]
    while pending:
        item = pending.pop()
        if isinstance(item,dict):
            _need(not any(k in item for k in ('extensions','extensionsUsed','extensionsRequired','skin','skins','targets','weights','animations','sparse')), 'unsupported extension/skin/morph/animation/sparse data')
            pending.extend(item.values())
        elif isinstance(item,list):
            pending.extend(item)
        elif type(item) is float:
            _need(math.isfinite(item), 'nonfinite JSON number')
    tables = {}
    for key in ('buffers','bufferViews','accessors','meshes','nodes','scenes','materials','images','textures','samplers'):
        value = doc.get(key,[])
        _need(isinstance(value,list) and len(value)<=MAX_RECORDS and all(isinstance(v,dict) for v in value), 'invalid or excessive '+key)
        tables[key]=value
    buffers = tables['buffers']
    _need(len(buffers)==1 and 'uri' not in buffers[0], 'require one embedded buffer')
    binary = chunks[1][1]
    length = _integer(buffers[0].get('byteLength'),len(binary),'buffer length')
    _need(len(binary)-length<=3, 'invalid BIN padding')
    for image in tables['images']:
        _need('uri' not in image and 'bufferView' in image, 'external or missing image data')
        _ref(tables['bufferViews'],image['bufferView'],'image view')
    for texture in tables['textures']:
        _ref(tables['images'],texture.get('source'),'texture image')
        if 'sampler' in texture: _ref(tables['samplers'],texture['sampler'],'texture sampler')
    for material in tables['materials']:
        pbr = material.get('pbrMetallicRoughness',{})
        _need(isinstance(pbr,dict),'invalid material')
        for owner,key in [(material,'normalTexture'),(material,'occlusionTexture'),(material,'emissiveTexture'),
                          (pbr,'baseColorTexture'),(pbr,'metallicRoughnessTexture')]:
            if key in owner:
                info = owner[key]
                _need(isinstance(info,dict),'invalid material texture')
                _ref(tables['textures'],info.get('index'),'material texture')
    for view in tables['bufferViews']:
        _need(type(view.get('buffer')) is int and view['buffer']==0, 'invalid buffer reference')
        start = _integer(view.get('byteOffset',0),length,'view offset')
        _integer(view.get('byteLength'),length-start,'view length')
        if 'byteStride' in view:
            stride = _integer(view['byteStride'],252,'stride')
            _need(stride>=4 and stride%4==0,'invalid stride')
    for a in tables['accessors']:
        view = _ref(tables['bufferViews'],a.get('bufferView'),'accessor view')
        _need(a.get('type') in ('SCALAR','VEC2','VEC3','VEC4'), 'unsupported accessor shape')
        _need(type(a.get('componentType')) is int and a['componentType'] in (5120,5121,5122,5123,5125,5126), 'unsupported accessor component')
        width = {5120:1,5121:1,5122:2,5123:2,5125:4,5126:4}[a['componentType']]
        n = {'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4}[a['type']]
        count = _integer(a.get('count'),MAX_DECODED*3,'accessor count')
        start = _integer(a.get('byteOffset',0),view['byteLength'],'accessor offset')
        stride = view.get('byteStride',width*n)
        _need(count>0 and stride>=width*n and stride%width==0 and start%width==0 and
              (view.get('byteOffset',0)+start)%width==0 and
              start+(count-1)*stride+width*n<=view['byteLength'], 'invalid accessor bounds/alignment')
        _need(type(a.get('normalized',False)) is bool, 'invalid normalized flag')
        for key in ('min','max'):
            if key in a: _vector(a[key],n,'accessor bounds')
    for item in tables['meshes']:
        _need(isinstance(item.get('name',''),str) and len(item.get('name',''))<=256,'invalid mesh name')
    cache, decoded, decoded_positions = {}, [0], [0]
    def accessor(index, position=False):
        key = (index,position)
        _integer(index,len(tables['accessors'])-1,'accessor')
        if key in cache: return cache[key]
        a = tables['accessors'][index]
        _need(not a.get('normalized',False), 'normalized geometry unsupported')
        kind = a.get('componentType')
        _need((position and kind==5126 and a.get('type')=='VEC3') or
              (not position and kind in (5121,5123,5125) and a.get('type')=='SCALAR'), 'unsupported geometry accessor')
        fmt,width = {5121:('B',1),5123:('H',2),5125:('I',4),5126:('f',4)}[kind]
        n = 3 if position else 1
        count = _integer(a.get('count'),MAX_DECODED if position else MAX_DECODED*3,'accessor count')
        _need(count>0, 'empty geometry accessor')
        decoded[0] += count
        _need(decoded[0]<=MAX_DECODED*4,'decoded accessor budget')
        view = _ref(tables['bufferViews'],a.get('bufferView'),'accessor view')
        start = _integer(a.get('byteOffset',0),view['byteLength'],'accessor offset')
        stride = view.get('byteStride',n*width)
        _need(stride>=n*width and stride%width==0 and start%width==0 and (view.get('byteOffset',0)+start)%width==0,'accessor alignment/stride')
        _need(start+(count-1)*stride+n*width<=view['byteLength'],'accessor exceeds view')
        base = view.get('byteOffset',0)+start
        values = [struct.unpack_from('<'+fmt*n,binary,base+i*stride) for i in range(count)]
        if position:
            decoded_positions[0] += count
            _need(decoded_positions[0]<=MAX_DECODED,'decoded position budget')
            _need(all(math.isfinite(x) and abs(x)<=1e30 for p in values for x in p),'invalid position')
            for name,fn in (('min',min),('max',max)):
                if name in a:
                    bound = _vector(a[name],3,'accessor '+name)
                    bound = [struct.unpack('<f',struct.pack('<f',x))[0] for x in bound]
                    actual = [fn(p[i] for p in values) for i in range(3)]
                    _need(all((bound[i]<=actual[i] if name=='min' else bound[i]>=actual[i]) for i in range(3)), 'invalid declared position bounds')
        else: values = [v[0] for v in values]
        cache[key]=values
        return values
    mesh_cache, decoded_triangles = {}, [0]
    def mesh(index):
        _integer(index,len(tables['meshes'])-1,'mesh')
        if index in mesh_cache: return mesh_cache[index]
        primitives = tables['meshes'][index].get('primitives')
        _need(isinstance(primitives,list) and 1<=len(primitives)<=MAX_RECORDS,'invalid primitives')
        result = []
        for primitive in primitives:
            _need(isinstance(primitive,dict) and type(primitive.get('mode',4)) is int and primitive.get('mode',4)==4,'only TRIANGLES supported')
            attributes = primitive.get('attributes')
            _need(isinstance(attributes,dict) and 'POSITION' in attributes,'missing POSITION')
            for attribute in attributes.values(): _ref(tables['accessors'],attribute,'attribute accessor')
            if 'material' in primitive: _ref(tables['materials'],primitive['material'],'material')
            p = accessor(attributes['POSITION'],True)
            indices = accessor(primitive['indices']) if 'indices' in primitive else range(len(p))
            _need(len(indices)%3==0 and all(i<len(p) for i in indices),'invalid triangle indices')
            decoded_triangles[0] += len(indices)//3
            _need(decoded_triangles[0]<=MAX_DECODED,'decoded triangle budget')
            result.extend(tuple(p[indices[i+j]] for j in range(3)) for i in range(0,len(indices),3))
        mesh_cache[index]=result
        return result
    for index in range(len(tables['meshes'])): mesh(index)
    for scene_item in tables['scenes']:
        roots_item = scene_item.get('nodes',[])
        _need(isinstance(roots_item,list) and len(roots_item)<=MAX_RECORDS,'invalid scene roots')
        for root in roots_item: _ref(tables['nodes'],root,'scene root')
    nodes = tables['nodes']
    parents = Counter()
    matrices = []
    for node in nodes:
        matrices.append(_matrix(node))
        if 'mesh' in node: _ref(tables['meshes'],node['mesh'],'node mesh')
        children = node.get('children',[])
        _need(isinstance(children,list) and len(children)<=MAX_RECORDS,'invalid children')
        for child in children:
            _ref(nodes,child,'child'); parents[child]+=1
            _need(parents[child]==1,'node has multiple parents')
        if 'name' in node: _need(isinstance(node['name'],str) and len(node['name'])<=256,'invalid node name')
    # Validate cycles even outside the active scene using bounded topological work.
    indegree = [parents[i] for i in range(len(nodes))]
    queue = [i for i,d in enumerate(indegree) if d==0]
    processed = 0
    while queue:
        index = queue.pop(); processed += 1
        for child in nodes[index].get('children',[]):
            indegree[child]-=1
            if indegree[child]==0: queue.append(child)
    _need(processed==len(nodes),'node hierarchy cycle')
    scene = _ref(tables['scenes'],doc.get('scene',0),'active scene')
    roots = scene.get('nodes',[])
    _need(isinstance(roots,list) and len(roots)<=MAX_RECORDS,'invalid roots')
    for root in roots:
        _ref(nodes,root,'root'); _need(not parents[root],'scene root has parent')
    identity = [[int(i==j) for j in range(4)] for i in range(4)]
    todo, visited, instances, drawn = [(i,identity) for i in reversed(roots)], set(), [], 0
    all_bounds = []
    while todo:
        index,parent = todo.pop()
        _need(index not in visited,'cycle or repeated scene node'); visited.add(index)
        node = nodes[index]; world = _mul(parent,matrices[index])
        todo.extend((child,world) for child in reversed(node.get('children',[])))
        if 'mesh' not in node: continue
        source = mesh(node['mesh']); drawn += len(source)
        _need(drawn<=MAX_DRAWN and len(instances)<MAX_INSTANCES,'drawn scene budget')
        def point(p):
            q = tuple(math.fsum(world[i][j]*p[j] for j in range(3))+world[i][3] for i in range(3))
            _need(all(math.isfinite(x) and abs(x)<=1e30 for x in q),'world position overflow')
            return (q[0],-q[2],q[1])
        determinant = _determinant(world)
        _need(math.isfinite(determinant) and determinant != 0, 'singular global transform')
        # glTF changes front-face winding for negative global determinant.
        # Normalize that drawn convention to outward-CCW for topology/volumes.
        triangles = [tuple(point(p) for p in (t if determinant>0 else (t[0],t[2],t[1]))) for t in source]
        bounds = _bounds([p for t in triangles for p in t])
        counts = _topology(triangles)
        name = node.get('name','')
        mesh_name = tables['meshes'][node['mesh']].get('name','')
        _need(isinstance(mesh_name,str) and len(mesh_name)<=256,'invalid mesh name')
        instances.append({'node':index,'name':name,'mesh':node['mesh'],'mesh_name':mesh_name,'bounds':bounds,'counts':counts})
        if bounds: all_bounds.extend((bounds['min'],bounds['max']))
    issues = [{'node':i['node'],'code':key,'count':i['counts'][key]} for i in instances for key in
              ('nonmanifold_edges','nonmanifold_vertices','winding_conflicts','degenerate_triangles','duplicate_triangles') if i['counts'][key]]
    if not drawn: issues.append({'code':'empty_scene','count':1})
    return {'ok':not issues,'coordinate_system':'native_z_up_metres','bounds':_bounds(all_bounds),
            'counts':{'instances':len(instances),'drawn_triangles':drawn,'decoded_triangles':decoded_triangles[0]},
            'instances':instances,'issues':issues}
