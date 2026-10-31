"""Independent f64 polygon-chain oracle for bounded precise cutting.

This module uses oriented triangle chains and signed fan caps, rather than the
engine's boundary-loop reconstruction, cap triangulation or generated mesh.
Overlapping signed cap fans are intentional integration chains, not production
geometry. Original represented source diagonals remain the comparison domain.
"""
import math

TOLERANCE = 2e-6


def sub(a,b):return [x-y for x,y in zip(a,b)]
def add(a,b):return [x+y for x,y in zip(a,b)]
def mul(a,t):return [x*t for x in a]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def unit(a):
    length=math.sqrt(dot(a,a));assert length>0
    return mul(a,1/length)


def distance(point,plane):return dot(sub(point,plane['origin']),plane['normal'])


def clip_polygon(points,plane,positive=False):
    """Sutherland-Hodgman clipping, preserving directed source corner order."""
    result=[];sign=1 if positive else -1
    for a,b in zip(points,points[1:]+points[:1]):
        da,db=sign*distance(a,plane),sign*distance(b,plane)
        if da>=0:result.append(a)
        if (da<0<db) or (db<0<da):
            result.append(add(a,mul(sub(b,a),da/(da-db))))
    return result


def fan(points):return [(points[0],points[i],points[i+1]) for i in range(1,len(points)-1)]


def flux(triangle):
    a,b,c=triangle
    return dot(a,cross(b,c))/6


def volume(triangles):return math.fsum(flux(t) for t in triangles)


def area(triangle):
    a,b,c=triangle;n=cross(sub(b,a),sub(c,a))
    return math.sqrt(dot(n,n))/2


def clipped_chain(triangles,plane,positive=False):
    """Closed signed chain after clipping; cap fans cancel each new open edge.

    A translated plane origin anchors all cap fans. Shared triangle edges cancel
    algebraically, and opposite hole loops subtract without a hole triangulator.
    The independent result is suitable for exact-domain volume integration only.
    """
    result=[]
    for triangle in triangles:
        polygon=clip_polygon(list(triangle),plane,positive)
        result.extend(fan(polygon))
        if len(polygon)<3:continue
        for a,b in zip(polygon,polygon[1:]+polygon[:1]):
            scale=max(1.,math.sqrt(dot(plane['normal'],plane['normal'])))
            if abs(distance(a,plane))<=1e-12*scale and abs(distance(b,plane))<=1e-12*scale:
                # Reverse the newly exposed surface edge to close its boundary.
                result.append((plane['origin'],b,a))
    return result


def prism_planes(profile,direction,depth):
    axis=unit(direction);assert depth>0
    normal=unit(cross(sub(profile[1],profile[0]),sub(profile[2],profile[1])))
    if dot(normal,axis)<0:profile=list(reversed(profile))
    planes=[dict(origin=profile[0],normal=mul(axis,-1)),
            dict(origin=add(profile[0],mul(axis,depth)),normal=axis)]
    for a,b in zip(profile,profile[1:]+profile[:1]):
        planes.append(dict(origin=a,normal=unit(cross(sub(b,a),axis))))
    assert all(distance(p,plane)<=1e-10 for plane in planes for p in profile)
    return planes


def convex_intersection(triangles,planes):
    chain=triangles
    for plane in planes:chain=clipped_chain(chain,plane)
    return chain


def difference_fragments(triangle,planes):
    """Disjoint retained source polygons outside a convex cutter."""
    active=list(triangle);result=[]
    for plane in planes:
        outside=clip_polygon(active,plane,True)
        if len(outside)>=3:result.append(outside)
        active=clip_polygon(active,plane)
        if len(active)<3:break
    return result


def section_segments(triangles,plane):
    """Read only directed source intersections, independent of output profiles."""
    result=[]
    for triangle in triangles:
        distances=[distance(p,plane) for p in triangle]
        assert all(abs(d)>1e-12 for d in distances),'tangent/coplanar source contact'
        polygon=clip_polygon(list(triangle),plane)
        for a,b in zip(polygon,polygon[1:]+polygon[:1]):
            if abs(distance(a,plane))<1e-10 and abs(distance(b,plane))<1e-10:
                result.append([a,b])
    return result


def section_loops(segments):
    remaining=[list(s) for s in segments];loops=[]
    def near(a,b):return max(abs(x-y) for x,y in zip(a,b))<1e-10
    while remaining:
        a,b=remaining.pop();loop=[a,b]
        while not near(loop[-1],loop[0]):
            matches=[i for i,(p,q) in enumerate(remaining) if near(p,loop[-1])]
            assert len(matches)==1,('open/ambiguous independent section',len(matches))
            p,q=remaining.pop(matches[0]);loop.append(q)
        loops.append(loop[:-1])
    return loops


def section_area(loops,normal):
    normal=unit(normal)
    return math.fsum(dot(cross(a,b),normal)/2 for loop in loops for a,b in zip(loop,loop[1:]+loop[:1]))
