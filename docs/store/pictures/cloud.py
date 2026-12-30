"""cloud.py <out.png>: the crossed-out cloud of picture 3, in the look of the Eqho Unlimited sign: round bands in flowing blues with a soft shine."""
import sys, math, numpy as np
from PIL import Image
BL=np.array([[0.01,0.15,0.78],[0.02,0.36,0.96],[0.03,0.60,1.00],[0.14,0.82,1.00],[0.55,0.96,1.00]],np.float32)
def smooth(a,b,x): t=np.clip((x-a)/(b-a),0,1); return t*t*(3-2*t)
def blues(x,y,light,blobs,base=.47):
    p=np.full(x.shape,base,np.float32)
    for (s,pw,bx,by) in blobs: p+=pw*np.exp(-((x-bx)**2+(y-by)**2)/(2*s*s))
    o=2*p-1; p=(.5+.5*o/np.sqrt(np.sqrt(1+o**4)))*4; i=np.clip(p.astype(int),0,3); f=(p-i)[...,None]
    a,b,c,d=[BL[np.clip(i+k,0,4)] for k in (-1,0,1,2)]
    col=np.clip(b+.5*f*((c-a)+f*((2*a-5*b+4*c-d)+f*(3*(b-c)+d-a))),0,.98); return col if light else -np.log(1-col)/1.25
def shade(d,dx,dy,rad,x,y,light,blobs,edge):
    cover=1-np.clip((d-rad+edge)/(2*edge),0,1); col=blues(x,y,light,blobs)
    nx,ny=dx/rad,dy/rad; nz=np.maximum(np.sqrt(np.maximum(1-nx*nx-ny*ny,0)),1e-3); l=np.sqrt(nx*nx+ny*ny+nz*nz); nx,ny,nz=nx/l,ny/l,nz/l
    rim=(1-nz)**2*np.maximum(1-nz,0)**.25
    if light: m=np.clip(rim*.36,0,.7)[...,None]; col=col*(1-m)+np.array([.44,.60,.86])*m
    else: col=col+(rim*.65*.85)[...,None]*np.array([.30,.55,1.0])
    f=np.maximum(-.4504*nx-.6005*ny+.6608*nz,0); sh=((f**64*.42+f**6*.12)*(.85 if light else 1))[...,None]
    col=np.clip(col+sh,0,1) if light else 1-np.exp(-(col+sh)*1.25); return col,cover*.985
def line(X,Y,pts,closed=False):
    P=np.array(pts,np.float32); A=P if closed else P[:-1]; B=np.roll(P,-1,0) if closed else P[1:]
    best=np.full(X.shape,1e9,np.float32); vx=np.zeros_like(best); vy=np.zeros_like(best)
    for (ax,ay),(bx,by) in zip(A,B):
        ex,ey=bx-ax,by-ay; t=np.clip(((X-ax)*ex+(Y-ay)*ey)/max(ex*ex+ey*ey,1e-9),0,1); dx,dy=X-ax-t*ex,Y-ay-t*ey; q=dx*dx+dy*dy; m=q<best; best=np.where(m,q,best); vx=np.where(m,dx,vx); vy=np.where(m,dy,vy)
    return np.sqrt(best),vx,vy
def smin(a,b,k): h=np.clip(.5+.5*(b-a)/k,0,1); return b*(1-h)+a*h-k*h*(1-h)
def cloud(X,Y):
    c=lambda x,y,r: np.hypot(X-x,Y-y)-r; bx,by=np.abs(X-.05)-.43,np.abs(Y-.25)-.15
    box=np.hypot(np.maximum(bx,0),np.maximum(by,0))+np.minimum(np.maximum(bx,by),0)
    return smin(smin(smin(c(-.40,.09,.31),c(.02,-.10,.43),.10),c(.47,.07,.33),.10),box,.02)
def outline():
    a=np.linspace(0,2*np.pi,260,endpoint=False); t=np.zeros(260)
    for _ in range(80): t-=np.minimum(cloud(.03+t*np.cos(a),.10+t*np.sin(a)),0)*.8
    p=np.stack([.03+t*np.cos(a),.10+t*np.sin(a)],1)
    for _ in range(3): p=(np.roll(p,1,0)+2*p+np.roll(p,-1,0))/4
    return p.tolist()
BLOBS=[(.80,-.56,.75,.55),(.76,-.52,-.2,1.1),(.70,.42,-.9,-.2),(.58,.40,-.55,-.75),(.56,-.42,.95,-.35),(.54,.38,.15,-.35),(.45,.38,-.75,.55),(.43,.40,.55,.05),(.47,.36,.1,-.95)]
def draw(light,S=1400,unit=560):
    y,x=np.mgrid[0:S,0:S].astype(np.float32); X=(x-S/2)/unit; Y=(y-S/2)/unit; e=.9/unit; out=np.zeros((S,S,3),np.float32); al=np.zeros((S,S),np.float32); near=np.full((S,S),9.,np.float32)
    def put(d,dx,dy,rad,shadow=0):
        nonlocal out,al,near
        if shadow: s=(1-smooth(0,.16,np.maximum(np.hypot(X-0,Y-0)*0+line_d-rad,0)))*shadow; out=out*(1-s[...,None])+np.array([.01,.10,.42])*(s*al)[...,None]
        col,cv=shade(d,dx,dy,rad,X/1.05,Y/1.05,light,BLOBS,e); out=out*(1-cv[...,None])+col*cv[...,None]; al=al*(1-cv)+cv; near=np.minimum(near,d-rad)
    put(*line(X,Y+.02,outline(),True),.105); q=line(X,Y,[(-.60,-.66),(.66,.64)]); line_d=q[0]; put(*q,.105,.62)
    g=np.exp(-np.maximum(near,0)*8.9)*(.16 if light else .34)*(1-smooth(0,.42,np.maximum(near,0)))*(1-al); halo=np.array([.10,.45,.95] if light else [.16,.46,1.])
    a=al+g; rgb=(out+halo*g[...,None])/np.maximum(a,1e-4)[...,None]; return Image.fromarray((np.dstack([np.clip(rgb,0,1),np.clip(a,0,1)])*255+.5).astype('uint8'),'RGBA')
if __name__=='__main__': draw(False,S=2800,unit=1120).save(sys.argv[1])
