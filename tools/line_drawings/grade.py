# grade.py <vecto program>: traces every drawing in the current folder as line art and compares the result with the known
# lines. Per drawing: found/known, and how many came out as one clean stroke. out/*.view.png shows strokes in colour and
# everything that stayed a filled shape in red.
import sys,re,json,glob,os,subprocess,math,colorsys,numpy as np
from concurrent.futures import ThreadPoolExecutor
from PIL import Image,ImageDraw
B=os.getcwd().replace('\\','/')+'/'; EXE=sys.argv[1] if len(sys.argv)>1 else 'vecto'; O=B+'out/'; os.makedirs(O,exist_ok=True)
def subs(d):
    out=[];cur=None;pts=None;anch=0
    for c,a in re.findall(r'([MLCZ])([^MLCZ]*)',d):
        v=[float(x) for x in re.findall(r'-?\d*\.?\d+',a)]
        if c=='M': pts=[(v[0],v[1])]; k=[1,True]; out.append((pts,k)); v=v[2:]; c='L'
        if c=='L':
            for i in range(0,len(v),2): pts.append((v[i],v[i+1])); k[0]+=1
        elif c=='C':
            for i in range(0,len(v),6):
                p0=np.array(pts[-1]);p1,p2,p3=(np.array(v[i+j:i+j+2]) for j in(0,2,4)); n=max(4,int(np.linalg.norm(p3-p0)/3)); k[0]+=1;k[1]=False
                for t in np.linspace(0,1,n+1)[1:]: pts.append(tuple((1-t)**3*p0+3*(1-t)**2*t*p1+3*(1-t)*t*t*p2+t**3*p3))
        elif c=='Z': pts.append(pts[0])
    return out
def read(f):
    st=[];fi=[]
    for m in re.finditer(r'<path ([^>]*)>',open(f,encoding='utf8').read()):
        a=dict(re.findall(r'([\w-]+)="([^"]*)"',m[1])); s=subs(a['d'])
        if a.get('fill')=='none': st+=[(p,k[0],k[1],float(a['stroke-width'])) for p,k in s]
        else: fi.append((a['fill'],[p for p,_ in s]))
    return st,fi
def dense(p,step=1.):
    p=np.array(p,float); o=[p[:1]]
    for a,b in zip(p[:-1],p[1:]): n=max(1,int(np.hypot(*(b-a))/step)); o.append(a+(b-a)*np.linspace(0,1,n+1)[1:,None])
    return np.concatenate(o)
def one(src):
    n=os.path.splitext(os.path.basename(src))[0]; t=json.load(open(B+n.split('_')[0]+'.json')); f=O+n+'.svg'
    ms=re.search(r'(\d+) ms',subprocess.run([EXE,'trace',src,'-o',f,'--style','lineart'],capture_output=True,text=True,errors='replace').stdout); st,fi=read(f); D=[dense(p) for p,*_ in st]
    bb=[(d.min(0)-3,d.max(0)+3) for d in D]; res={}
    def cover(P,tol):
        got=[]
        for i,d in enumerate(D):
            if (bb[i][0]>P.max(0)).any() or (bb[i][1]<P.min(0)).any(): continue
            c=(((P[:,None]-d[None])**2).sum(2).min(1)<tol*tol); 
            if c.sum()>3: got.append((c,i))
        return got
    miss=[]
    for x0,y0,x1,y1,w,kind in t['L']:
        L=math.hypot(x1-x0,y1-y0); P=np.array([(x0+(x1-x0)*s,y0+(y1-y0)*s) for s in np.linspace(0,1,max(6,int(L/3)))]); u=np.array([x1-x0,y1-y0])/L; g=[]
        for c,i in cover(P,1.6):
            q=D[i]; near=np.abs((q-P[0])@np.array([-u[1],u[0]]))<1.6
            if near.sum()*1.0>max(6,.5*c.sum()*L/len(P)): g.append((c,i))
        al=np.zeros(len(P),bool)
        for c,_ in g: al|=c
        found=al.mean()>.88; clean=any(c.mean()>.93 and st[i][1]==2 and st[i][2] and abs(len(D[i])-1-L)<max(8,.03*L) for c,i in g)
        r=res.setdefault(kind,[0,0,0]); r[0]+=1; r[1]+=found; r[2]+=clean
        if not found: miss.append((x0,y0,x1,y1))
    for nm,arr in(('circle',[(x,y,r,0,360) for x,y,r,w in t['C']]),('arc',[(x,y,r,a,b) for x,y,r,a,b,w in t['A']])):
        for x,y,r,a,b in arr:
            P=np.array([(x+r*math.cos(math.radians(q)),y+r*math.sin(math.radians(q))) for q in np.linspace(a,b,max(24,int(r)))]); g=cover(P,1.6); al=np.zeros(len(P),bool)
            for c,_ in g: al|=c
            e=res.setdefault(nm,[0,0,0]); e[0]+=1; e[1]+=al.mean()>.88; e[2]+=any(c.mean()>.95 and np.mean(abs(np.hypot(*(D[i]-[x,y]).T)-r)<1.6)>.95 for c,i in g)
    im=Image.open(src); Z=2; v=Image.new('RGB',(im.width*Z,im.height*Z),'white'); g=ImageDraw.Draw(v)
    for col,ps in fi:
        if col.lower() in('#ffffff','#fefefe') : continue
        for p in ps: g.line([(a*Z,b*Z) for a,b in p],fill=(225,40,40),width=2)
    for i,(p,k,s,w) in enumerate(st): c=colorsys.hsv_to_rgb((i*.381)%1,.95,.72); g.line([(a*Z,b*Z) for a,b in p],fill=tuple(int(255*q) for q in c),width=max(2,round(w*Z*.8)))
    v.save(O+n+'.view.png'); ink=[c for c,_ in fi]; return n,res,len(st),len(fi),ms and ms[1]
if __name__=='__main__':
    S=sorted(glob.glob(B+'*.png')+glob.glob(B+'*_scan.jpg')); T={}
    with ThreadPoolExecutor(3) as x:
        for n,r,a,b,ms in x.map(one,S):
            print(f"{n:11}{a:4} strokes {b:4} fills {ms} ms  "+'  '.join(f'{k} {v[1]}/{v[0]} clean {v[2]}' for k,v in r.items()))
            for k,v in r.items(): q=T.setdefault(k,[0,0,0]); [q.__setitem__(i,q[i]+v[i]) for i in range(3)]
    s=[sum(v[i] for v in T.values()) for i in range(3)]; print('ALL  '+'  '.join(f'{k} {v[1]}/{v[0]} clean {v[2]}' for k,v in T.items())); print(f'SUM found {s[1]}/{s[0]} = {s[1]/s[0]:.0%}, one clean line {s[2]/s[0]:.0%}')
