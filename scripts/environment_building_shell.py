"""Editable L-shaped hillside house, composed from owned native constructors."""
import copy
from environment_courtyard import IDENTITY, target


def cutaway(manifest):
    result=copy.deepcopy(manifest)
    hidden={'roof','upper_walls','upper_floor','gable_left','gable_right','gable_front','gable_back'}
    result['instances']=[i for i in result['instances'] if i['part'] not in hidden]
    result['parts']=[p for p in result['parts'] if p['name'] not in hidden]
    return [('closed',manifest),('cutaway',result)]


def recipe(controls):
    c=copy.deepcopy(controls)
    length,depth,ww,wl=[c[k] for k in ('main_length','main_depth','wing_width','wing_length')]
    floor=c['floor_elevation'];second=floor+c['floor_height'];wall_top=second+2.75
    outline=[[0,0],[length,0],[length,depth],[ww,depth],[ww,wl],[0,wl]]
    outer=[[-.125,-.125],[length+.125,-.125],[length+.125,depth+.125],[ww+.125,depth+.125],[ww+.125,wl+.125],[-.125,wl+.125]]
    steps=[];parts=[];instances=[]
    def add(name,action):steps.append(dict(name=name,action=action))
    def edit(name,source,kind,**kwargs):add(name,dict(kind='edit',target=source,operation=dict(kind=kind,**kwargs)))
    def stage(name,source=None,z=0):
        pivot=-64*(len(parts)+1)
        edit(name+'_stage',dict(source=dict(kind='vertices',target=source or target(name,'faces',1,32768)),entity_kind='vertex',min_count=1,max_count=32768),
             'transform',matrix=IDENTITY,offset=[pivot,0,0])
        parts.append(dict(name=name,selection=name+'.faces',pivot=[pivot,0,0],sockets={}))
        instances.append(dict(name=name,part=name,placement=dict(kind='frame',frame=dict(translation=[0,0,z],rotation=IDENTITY))))
    heights=[-.5+.015625*(-4+5*i)+.03125*(-4+5*j) for j in range(5) for i in range(5)]
    add('terrain',dict(kind='game_surface',surface=dict(kind='heightfield',size=[20,20],divisions=[4,4],heights=heights,diagonal='southwest_northeast',base=-1),origin=[6,6,0],material=0))
    edit('foundation',target('terrain','top',32,32),'terrain_footprint',params=dict(footprint=outer,top_plane=[floor,0,0],vertical_offset=16,material=1))
    stage('foundation',z=-16)
    stage('terrain')
    openings=[dict(segment=0,position=dict(kind='fraction',value=.25),width=1.5,sill=0,height=2.25),
              dict(segment=0,position=dict(kind='fraction',value=.75),width=1.5,sill=1,height=1.25),
              dict(segment=1,position=dict(kind='fraction',value=.5),width=1.5,sill=1,height=1.25),
              dict(segment=4,position=dict(kind='fraction',value=.5),width=1.5,sill=1,height=1.25),
              dict(segment=5,position=dict(kind='fraction',value=.5),width=1.5,sill=1,height=1.25)]
    wall_specs={}
    for name,base,top in [('lower_walls',floor,second-.25),('upper_walls',second,wall_top+c['roof_pitch']*.125)]:
        holes=copy.deepcopy(openings)
        if name=='upper_walls':holes[0].update(sill=1,height=1.25)
        params=dict(nodes=outline,segments=[[i,(i+1)%6] for i in range(6)],thickness=.25,base_elevation=base,top_elevation=top,openings=holes,material=2)
        wall_specs[name]=params;add(name,dict(kind='wall_path',params=params));stage(name)
    # One explicit T partition is a separate joined solid inside the lower room.
    partition=dict(nodes=[[7,2],[9,2],[11,2],[9,4.5]],segments=[[0,1],[1,2],[1,3]],thickness=.125,base_elevation=floor,top_elevation=second-.25,openings=[],material=2)
    add('partition',dict(kind='wall_path',params=partition));stage('partition')
    def loft(name,points,holes,base,top,material):
        sections=[dict(outer=dict(kind='polygon',points=points),holes=holes,origin=[0,0,z],axis_u=[1,0,0],axis_v=[0,1,0]) for z in [base,top]]
        add(name,dict(kind='loft',sections=sections,material=material));stage(name)
    stair_hole=dict(name='stairwell',shape=dict(kind='polygon',points=[[1,1],[1,3.5],[5.5,3.5],[5.5,1]]))
    loft('upper_floor',outer,[stair_hole],second-.25,second,3)
    stairs=dict(origin=[1,1],direction=[1,0],start_elevation=floor,end_elevation=second,width=1.25,
        flight_riser_counts=[10,10],tread_depth=.25,bottom_elevation=floor-.125,start_landing=.75,end_landing=.75,turn='left_half',material=3)
    add('stairs',dict(kind='stair_flights',params=stairs));stage('stairs')
    roof=dict(footprint=dict(kind='joined_wings',min=[0,0],main_length=length,main_depth=depth,wing_width=ww,wing_length=wl),
        style='gable',eave_height=wall_top+.25-c['roof_pitch']*.375,pitch=c['roof_pitch'],thickness=.25,overhang=.375,material=4)
    add('roof',dict(kind='building_roof',params=roof));stage('roof')
    # Gable infills use existing lofts. Each remains a separately editable body.
    for name,span,origin,u,v,offset in [
        ('gable_left',depth,[0,0,wall_top],[0,1,0],[0,0,1],[-.125,0,0]),
        ('gable_right',depth,[length,0,wall_top],[0,1,0],[0,0,1],[-.125,0,0]),
        ('gable_front',ww,[0,0,wall_top],[1,0,0],[0,0,1],[0,-.125,0]),
        ('gable_back',ww,[0,wl,wall_top],[1,0,0],[0,0,1],[0,-.125,0])]:
        triangle=[[-.125,0],[span+.125,0],[span/2,c['roof_pitch']*(span/2+.125)]]
        sections=[]
        for sign in [1,-1]:
            sections.append(dict(outer=dict(kind='polygon',points=triangle),holes=[],origin=[origin[i]+sign*offset[i] for i in range(3)],axis_u=u,axis_v=v))
        add(name,dict(kind='loft',sections=sections,material=2));stage(name)
    materials={str(i):dict(base_color=color,metallic=0,roughness=.9,double_sided=False) for i,color in enumerate([
        [.24,.35,.17,1],[.40,.42,.43,1],[.77,.70,.55,1],[.45,.30,.17,1],[.17,.25,.29,1]])}
    return dict(program=dict(version=1,parameters={},steps=steps),assembly=dict(parts=parts,instances=instances),materials=materials,controls=c,
        checks=dict(parts=len(parts),steps=len(steps),outline=outer,walls=wall_specs,partition=partition,roof=roof,stairs=stairs,second_floor=second,wall_top=wall_top,stair_hole=[1,5.5,1,3.5]))
