"""Frozen sampled hillside, conforming foundation/path and rigid tree placement kit."""
import copy
import math
from environment_building import recipe as building
from environment_tree_controls import recipe as tree

IDENTITY=[[1,0,0],[0,1,0],[0,0,1]]
HOUSE_X=.625
TREE_SITES=[(-6,3.5),(6,4.5),(7,-3)]
TREE_CONTROLS=[{},dict(height=7,branch_spread=1,crown_width=.75,crown_height=1.2,seed=17),
               dict(height=4.2,branch_spread=2.2,crown_width=1.4,crown_height=.65,seed=42)]


def ground(c,x,y):
    """Piecewise barycentric height on the frozen SW_NE triangles (no analytic hill)."""
    sx,sy=c['size'];nx,ny=c['divisions']
    if not -sx/2<=x<=sx/2 or not -sy/2<=y<=sy/2:
        raise ValueError('sample outside frozen terrain')
    gx=(x/sx+.5)*nx;gy=(y/sy+.5)*ny
    ix=max(0,min(nx-1,math.floor(gx)));iy=max(0,min(ny-1,math.floor(gy)))
    u,v=gx-ix,gy-iy
    h=c['heights']; a=h[iy*(nx+1)+ix];b=h[iy*(nx+1)+ix+1]
    d=h[(iy+1)*(nx+1)+ix];e=h[(iy+1)*(nx+1)+ix+1]
    return a+(b-a)*u+(e-b)*v if u>=v else a+(e-d)*u+(d-a)*v


def rectangle_range(c,xmin,xmax,ymin,ymax):
    """Extrema on every frozen terrain triangle clipped to an axis-aligned rectangle."""
    sx,sy=c['size'];nx,ny=c['divisions'];values=[]
    for j in range(ny):
        for i in range(nx):
            a=[-sx/2+i*sx/nx,-sy/2+j*sy/ny];b=[a[0]+sx/nx,a[1]]
            d=[a[0],a[1]+sy/ny];e=[b[0],d[1]]
            for polygon in [[a,b,e],[a,e,d]]:
                for axis,bound,sign in [(0,xmin,1),(0,xmax,-1),(1,ymin,1),(1,ymax,-1)]:
                    old=polygon;polygon=[]
                    for k,p in enumerate(old):
                        q=old[(k+1)%len(old)];ip=sign*(p[axis]-bound)>=0;iq=sign*(q[axis]-bound)>=0
                        if ip:polygon.append(p)
                        if ip!=iq:
                            t=(bound-p[axis])/(q[axis]-p[axis])
                            r=[p[n]+t*(q[n]-p[n]) for n in range(2)];r[axis]=bound;polygon.append(r)
                values.extend(ground(c,*p) for p in polygon)
    if not values:raise ValueError('rectangle has no terrain coverage')
    return min(values),max(values)


def target(step,role='faces',minimum=1,maximum=100000):
    return dict(source=dict(kind='output',step=step,role=role),entity_kind='face',min_count=minimum,max_count=maximum)


def recipe(controls):
    c=copy.deepcopy(controls)
    if c['size']!=[25,20] or c['divisions']!=[20,16] or c['diagonal']!='southwest_northeast':
        raise ValueError('This bounded fixture requires its frozen terrain grid and diagonals')
    if len(c['heights'])!=357 or not all(isinstance(h,(float,int)) and not isinstance(h,bool) and math.isfinite(h) for h in c['heights']):
        raise ValueError('Expected 357 finite frozen heights')
    floor=max(ground(c,HOUSE_X+x,y) for x in [-3.125+1.25*i for i in range(6)] for y in [-2.5+1.25*j for j in range(5)])+.24
    house=building(dict(width=6,depth=4.75,floor_elevation=floor))
    house['steps']=[s for s in house['steps'] if s['name'] not in ('cottage_foundation','cottage_entry_step')]
    house['parts']=[p for p in house['parts'] if p['name'] not in ('cottage_foundation','cottage_entry_step')]
    house['instances']=[p for p in house['instances'] if p['part'] not in ('cottage_foundation','cottage_entry_step')]
    for i in house['instances']:i['placement']['frame']['translation'][0]+=HOUSE_X
    trees=[tree(k,namespace=n,source_slot=slot) for k,n,slot in zip(TREE_CONTROLS,['a','b','c'],[40,48,56])]
    result=dict(program=dict(version=1,parameters={},steps=[]),assembly=dict(parts=[],instances=[]),materials={},controls=c,
                checks=dict(floor=floor,tree_sites=TREE_SITES,tree_names=['a','b','c']))
    for t in trees:
        result['program']['steps']+=t['steps'];result['assembly']['parts']+=t['parts'];result['assembly']['instances']+=t['instances'];result['materials'].update(t['materials'])
    steps=result['program']['steps'];parts=result['assembly']['parts'];instances=result['assembly']['instances']
    def put(name,pivot=(0,0,0),translation=(0,0,0),rotation=None,selection=None):
        parts.append(dict(name=name,selection=selection or name+'.faces',pivot=list(pivot),sockets={}))
        instances.append(dict(name=name,part=name,placement=dict(kind='frame',frame=dict(translation=list(translation),rotation=rotation or IDENTITY))))
    def stage(name,offset,role='faces',lo=1,hi=100000):
        steps.append(dict(name=name+'_stage',action=dict(kind='edit',target=dict(source=dict(kind='vertices',target=target(name,role,lo,hi)),entity_kind='vertex',min_count=1,max_count=100000),operation=dict(kind='transform',matrix=IDENTITY,offset=offset))))
    steps.append(dict(name='terrain',action=dict(kind='game_surface',surface=dict(kind='heightfield',**c),origin=[0,0,0],material=20)))
    top=floor-.07;first_y=-4.75/2-.39;tread=.34
    for count in range(1,13):
        last_y=first_y-(count-1)*tread;landing=ground(c,HOUSE_X,last_y-tread/2)
        rise=(top-landing)/count
        if 0<rise<=.18:break
    else:raise ValueError('Entry needs over 12 steps')
    path=[[HOUSE_X,last_y-tread/2-.2],[-.7,-5.8],[1.4,-7.4],[-.4,-9.2]]
    steps.append(dict(name='path',action=dict(kind='edit',target=target('terrain','top',640,640),operation=dict(kind='terrain_strip',params=dict(path=path,width=1,thickness=.12,vertical_offset=.16,miter_limit=4)))))
    steps.append(dict(name='path_material',action=dict(kind='edit',target=dict(source=dict(kind='union',targets=[target('path',r) for r in ['top','bottom','sides']]),entity_kind='face',min_count=1,max_count=100000),operation=dict(kind='set_material',material=24))))
    stage('path',[-128,0,0]);put('path',[-128,0,0],[0,0,-.08],selection='path.faces')
    # Terrain must move only after the strip has frozen its original source domain.
    stage('terrain',[-64,0,0],lo=1352,hi=1352);put('terrain',[-64,0,0])
    heights=[-ground(c,HOUSE_X+(-3.125+1.25*i),-(-2.5+1.25*j)) for j in range(5) for i in range(6)]
    steps.append(dict(name='cottage_foundation',action=dict(kind='game_surface',surface=dict(kind='heightfield',size=[6.25,5],divisions=[5,4],heights=heights,diagonal='southeast_northwest',base=-floor),origin=[0,0,0],material=3)))
    put('cottage_foundation',translation=[HOUSE_X,0,0],rotation=[[1,0,0],[0,-1,0],[0,0,-1]])
    steps+=house['steps'];parts+=house['parts'];instances+=house['instances'];result['materials'].update(house['materials'])
    stairchecks=[]
    for i in range(count):
        y=first_y-i*tread
        ground_min,ground_max=rectangle_range(c,HOUSE_X-.9,HOUSE_X+.9,y-tread/2,y+tread/2)
        bottom=ground_min-.03;upper=top-i*rise
        if upper<=ground_max:raise ValueError('Frozen stair tread intersects terrain')
        name='entry_'+str(i);pivot=[16*(68+i),0,0]
        steps.append(dict(name=name,action=dict(kind='game_surface',surface=dict(kind='segmented_box',size=[1.8,tread,upper-bottom],divisions=[1,1,1]),origin=[pivot[0],0,(upper-bottom)/2],material=3)))
        put(name,pivot,[HOUSE_X,y,bottom]);stairchecks.append(dict(name=name,top=upper,bottom=bottom,terrain_min=ground_min,terrain_max=ground_max))
    result['materials']['24']=dict(base_color=[.62,.51,.35,1],metallic=0,roughness=.92,double_sided=False)
    result['materials'].update({'20':dict(base_color=[.26,.38,.15,1],metallic=0,roughness=.95,double_sided=False)})
    result['checks'].update(stairs=stairchecks,rise=rise,path=path,steps=len(steps),parts=len(parts),instances=len(instances))
    if len(steps)>128:raise ValueError('Native program step budget exceeded')
    return result
