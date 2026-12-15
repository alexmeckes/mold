"""Machined pocket with separate discontinuous cutter charts, signed zero and a non-affine single-bit witness."""
import argparse,copy,json,struct
from fractions import Fraction as F
from pathlib import Path
from painted_boolean_pocket import Client,KernelError,point3,volume,resolved

def fbits(v):return struct.unpack('>I',struct.pack('>f',v))[0]
def ff(bits):return struct.unpack('>f',struct.pack('>I',bits))[0]
def box(c,size):
    p=dict(version=1,parameters={},steps=[dict(name='base',action=dict(kind='box',size=size))])
    c.apply([dict(command='define_program',program=p),dict(command='bake_program')],request_id='stock')
    return c.call(dict(command='get_mesh'))['mesh']
def fields(code,p):
    x,y,z=p
    return ([float(x*2+2*code),float(y/4+z/2)],[float((1+x)/4),float((1+y)/4),float(z/4) if z else -0.,float(F(code,8))])
def run(a):
 rows={}
 for ref in (True,False):
    with Client(a.binary.resolve(),reference=ref) as c:tool=box(c,[2,2,2])
    for v in tool['vertices'].values():v[2]+=1
    g=tool.setdefault('game_attributes',{});g['uv1']={};g['colors']={}
    origins={};roles={};selected=None
    for code,(k,f) in enumerate(sorted(tool['faces'].items()),1):
        pos=[point3(tool,i) for i in f['vertices']]
        axis=next(a for a in range(3) if len({p[a] for p in pos})==1)
        f['material']=22;uv,rgba=zip(*(fields(code,p) for p in pos))
        g['uv1'][k]=list(uv);g['colors'][k]=list(rgba);roles['side_'+str(code)]=[int(k)]
        origins[code]=(axis,pos[0][axis],set(pos))
        if axis==0 and pos[0][axis]==1:selected=(k,code)
    assert selected
    for mode in ('bare','affine','ties','single_bit'):
        with Client(a.binary.resolve(),reference=ref) as c:
            state=box(c,[6,4,2]);rev=c.revision;operand=copy.deepcopy(tool)
            if mode=='bare':operand['game_attributes']={}
            if mode=='ties':
                for k,face in operand['faces'].items():
                    for ix,vertex in enumerate(face['vertices']):
                        z=point3(operand,vertex)[2]
                        assert z in [0,2]
                        # At z=1 these adjacent encodings tie in opposite directions.
                        operand['game_attributes']['uv1'][k][ix][0]=ff(0x3F000000+int(z==2))
                        operand['game_attributes']['colors'][k][ix][0]=ff(0x3F000001+int(z==2))
            if mode=='single_bit':
                # At x=+1 all four authored red values are 0.5. Only one
                # changes by one binary32 step, breaking this face's affinity.
                corner=operand['game_attributes']['colors'][selected[0]][0]
                assert corner[0]==.5;corner[0]=ff(fbits(.5)+1)
            kind='attributed_boolean_solid' if a.new else 'boolean_solid'
            q=dict(kind=kind,parameters=dict(kind='difference',operand=operand,operand_roles=roles))
            backend=c.call(dict(command='capabilities'))['backend']
            try:c.apply([dict(command='operation',operation=q,output_prefix='pocket')],request_id='cut')
            except KernelError as e:
                assert mode=='single_bit' or not a.new and mode in ('affine','ties'),(mode,e)
                assert ('affine' if a.new else 'constant channel') in str(e).lower(),e
                assert c.revision==rev and c.call(dict(command='get_mesh'))['mesh']==state
                row=dict(rejected=True,diagnostic=str(e),rollback=True)
            else:
                assert mode=='bare' or a.new and mode in ('affine','ties')
                m=c.call(dict(command='get_mesh'))['mesh']
                assert volume(m)==44
                stock=resolved(c,'pocket.source_surfaces');cut=resolved(c,'pocket.cut_surfaces')
                assert len(stock)==17 and len(cut)==5
                assert c.call(dict(command='ray_cast',origin=[0,0,3],direction=[0,0,-1]))['hit']['point']==[0,0,0]
                assert not c.call(dict(command='intersections'))['intersections']
                corners=negzeros=ties=0
                if mode in ('affine','ties'):
                    out=m['game_attributes']
                    assert all(str(i) not in out['colors'] and str(i) not in out['uv1'] for i in stock)
                    for code,(axis,d,frozen) in origins.items():
                        if axis==2 and d==2:continue
                        [fid]=resolved(c,'pocket.operand.side_'+str(code));k=str(fid)
                        assert fid in cut and m['faces'][k]['material']==22
                        assert len(m['faces'][k]['vertices'])==len(out['uv1'][k])==len(out['colors'][k])
                        for v,uv,col in zip(m['faces'][k]['vertices'],out['uv1'][k],out['colors'][k]):
                            p=point3(m,v);assert p[axis]==d;want_uv,want_rgba=fields(code,p)
                            if mode=='ties':
                                z=p[2];assert z in [0,1,2]
                                want_uv[0]=ff(0x3F000000+int(z==2))
                                want_rgba[0]=ff(0x3F000001+int(z>=1))
                                if z==1:ties+=1
                            assert list(map(fbits,uv))==list(map(fbits,want_uv)) and list(map(fbits,col))==list(map(fbits,want_rgba)),(p,code,col,want_rgba)
                            if p in frozen and p[2]==0:assert fbits(col[2])==0x80000000;negzeros+=1
                            corners+=1
                    assert negzeros>=4 and corners>=20
                if mode=='ties':assert ties>=8
                row=dict(round_to_even_midpoint_corners=ties,volume=44,cut_faces=5,stock_faces=17,physical_uv_color_corners=corners,preserved_signed_zero_corners=negzeros)
            rows[backend+'/'+mode]=row
 a.out.write_text(json.dumps(rows,indent=2)+'\n')
if __name__=='__main__':
 p=argparse.ArgumentParser()
 for k in ('out','binary'):p.add_argument('--'+k,type=Path,required=True)
 p.add_argument('--new',action='store_true');run(p.parse_args())
