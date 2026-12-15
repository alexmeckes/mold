"""Private analytic judging surfaces; never expose to a contestant.

These are reference samplings for distance grading, not mandated tessellations.
Coordinates are metres, right-handed Z-up. Only numpy and the Python stdlib.
"""
import numpy as np

CASES = {
 'c01': ('mechanical-prop', 1, 0, 0.0025, 4000),
 'c02': ('procedural-routing', 1, 0, 0.003, 6000),
 'c03': ('architecture', 1, 0, 0.003, 4000),
 'c04': ('terrain', 1, 1, 0.006, 12000),
 'c05': ('organic-surface', 1, 1, 0.003, 10000),
 'c06': ('cloth-surface', 1, 1, 0.004, 10000),
}


def grid(rows, cyclic=False):
    a=np.asarray(rows,float); nr,nc,_=a.shape; f=[]
    for i in range(nr-1):
        for j in range(nc if cyclic else nc-1):
            k=(j+1)%nc; p=i*nc+j; q=i*nc+k; r=(i+1)*nc+j; s=(i+1)*nc+k
            f.extend([(p,q,s),(p,s,r)])
    return a.reshape((-1,3)), np.asarray(f,int)


def target(case, stage):
    revised=stage=='revised'
    if case=='c01':
        # A waisted cable spool with two tapered flange shoulders and an axial bore.
        h=.36 if revised else .30
        profile=[(.055,0),(.18,0),(.18,.035),(.10,.060),(.10,h-.060),(.18,h-.035),(.18,h),(.055,h)]
        theta=np.arange(96)*2*np.pi/96
        rows=[[[r*np.cos(t),r*np.sin(t),z] for t in theta] for r,z in profile]
        rows.append(rows[0]); v,f=grid(rows,True)
    elif case=='c02':
        # Capped hollow quarter elbow, centreline in XZ plane, Y transverse.
        R=.60 if revised else .45; ro=.075; ri=.055
        a=np.linspace(0,np.pi/2,33); t=np.arange(32)*2*np.pi/32
        rows=[]
        for r,aa in [(ro,a),(ri,a[::-1])]:
            rows += [[[ (R+r*np.cos(q))*np.cos(p), r*np.sin(q), (R+r*np.cos(q))*np.sin(p)] for q in t] for p in aa]
        rows.append(rows[0]); v,f=grid(rows,True)
    elif case=='c03':
        # A solid archway, its polygon follows the inner semicircular arch.
        r=.75 if revised else .60; outer=1.20; top=2.00; spring=.80; d=.25
        poly=[[-outer,0],[ -r,0],[-r,spring]]
        poly += [[r*np.cos(t),spring+r*np.sin(t)] for t in np.linspace(np.pi,0,65)[1:]]
        poly += [[r,0],[outer,0],[outer,top],[-outer,top]]
        # Planar ear clipping for the concave cap; private grader reference only.
        p=np.asarray(poly); ids=list(range(len(p))); cap=[]
        def cross(a,b,c):
            u=b-a; w=c-a; return u[0]*w[1]-u[1]*w[0]
        while len(ids)>3:
            for k,b in enumerate(ids):
                aa=ids[k-1]; cc=ids[(k+1)%len(ids)]
                if cross(p[aa],p[b],p[cc])<=1e-12: continue
                def inside(q):
                    return min(cross(p[aa],p[b],q),cross(p[b],p[cc],q),cross(p[cc],p[aa],q))>=-1e-12
                if any(inside(p[j]) for j in ids if j not in (aa,b,cc)): continue
                cap.append((aa,b,cc)); ids.pop(k); break
            else: raise ValueError('reference ear clipping failed')
        cap.append(tuple(ids)); n=len(p)
        v=np.array([[x,y,z] for y in (-d/2,d/2) for x,z in p]); f=[]
        for a,b,c in cap: f.extend([(a,b,c),(a+n,c+n,b+n)])
        for i in range(n):
            j=(i+1)%n; f.extend([(i,j+n,j),(i,i+n,j+n)])
        f=np.asarray(f)
    elif case=='c04':
        # Heightfield with a diagonal gully and two unequal smooth hills.
        amp=.30 if revised else .20
        rows=[]
        for y in np.linspace(-1,1,41):
            row=[]
            for x in np.linspace(-1.5,1.5,49):
                z=.32*np.exp(-((x+.65)**2/.30+(y-.25)**2/.22)) + amp*np.exp(-((x-.65)**2/.20+(y+.30)**2/.30)) - .10*np.exp(-(y-.35*x)**2/.025)
                row.append([x,y,z])
            rows.append(row)
        v,f=grid(rows)  # +Z orientation
    elif case=='c05':
        # A rounded hood/head shell: upper ellipsoid truncated at an open neck.
        # A local cheek swell is an authored geometric edit, not global scaling.
        bulge=.045 if revised else .015
        a=np.linspace(0,2*np.pi,65)[:-1]; ph=np.linspace(.22,np.pi,33)[:-1]
        rows=[]
        for p in ph:
            row=[]
            for t in a:
                x=.25*np.sin(p)*np.cos(t); y=.20*np.sin(p)*np.sin(t); z=.35*np.cos(p)
                # cheeks are at both X sides; decay to the poles preserves the neck.
                x += np.sign(x)*bulge*np.sin(p)**4*np.cos(t)**4
                row.append([x,y,z])
            rows.append(row)
        # Neck is at +Z; closes at lower pole. This is a deliberately non-spherical surface.
        v,f=grid(rows,True); pole=len(v); v=np.vstack([v,[0,0,-.35]])
        n=len(a); start=(len(rows)-1)*n
        f=np.vstack([f,[(start+j,start+(j+1)%n,pole) for j in range(n)]])
        f=f[:,::-1]
    elif case=='c06':
        # Hanging cloth flag: waved depth and scalloped lower edge, pinned top edge.
        depth=.14 if revised else .09; rows=[]
        for u in np.linspace(0,1,33):
            row=[]
            for x in np.linspace(-.60,.60,41):
                bottom=-1+.12*np.cos(3*np.pi*(x+.60)/1.20)
                z=u*bottom
                y=depth*u*np.sin(2*np.pi*(x+.60)/1.20)+.025*u*u
                row.append([x,y,z])
            rows.append(row)
        v,f=grid(rows)
    else: raise ValueError('unknown case')
    # Weld only mathematical seams in the reference; repair its outward orientation.
    keys=np.round(v,10); _,first,inv=np.unique(keys,axis=0,return_index=True,return_inverse=True)
    v=v[first]; f=inv[f]
    f=f[np.array([len(set(t))==3 for t in f])]
    if CASES[case][2]==0:
        vol=np.einsum('ij,ij->i',v[f[:,0]],np.cross(v[f[:,1]],v[f[:,2]])).sum()/6
        if vol<0: f=f[:,::-1]
    return v,f
