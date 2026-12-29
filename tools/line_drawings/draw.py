# Makes three technical drawings with known answers in the current folder: name.png (clean),
# name_scan.jpg (scanned look) and name.json (lines, circles, arcs). Needs Pillow, numpy and Arial.
import math,json,random
import numpy as np
from PIL import Image,ImageDraw,ImageFont,ImageFilter
S=4
class D:
    def __init__(s,w,h): s.w,s.h=w,h; s.im=Image.new('L',(w*S,h*S),255); s.d=ImageDraw.Draw(s.im); s.L=[];s.C=[];s.A=[];s.T=[]
    def _l(s,a,b,w):
        x0,y0,x1,y1=[v*S for v in (*a,*b)]; s.d.line((x0,y0,x1,y1),fill=0,width=round(w*S)); r=w*S/2
        for x,y in((x0,y0),(x1,y1)): s.d.ellipse((x-r,y-r,x+r,y+r),fill=0)
    def line(s,x0,y0,x1,y1,w=2,kind='line'): s._l((x0,y0),(x1,y1),w); s.L.append([x0,y0,x1,y1,w,kind])
    def dash(s,x0,y0,x1,y1,w=1.5,p=(26,6,5,6)):
        n=math.hypot(x1-x0,y1-y0); t=0;i=0
        while t<n:
            e=min(n,t+p[i%len(p)])
            if i%2==0 and e-t>2: s._l((x0+(x1-x0)*t/n,y0+(y1-y0)*t/n),(x0+(x1-x0)*e/n,y0+(y1-y0)*e/n),w)
            t=e;i+=1
    def circle(s,x,y,r,w=2):
        s.d.ellipse([(x-r-w/2)*S,(y-r-w/2)*S,(x+r+w/2)*S,(y+r+w/2)*S],outline=0,width=round(w*S)); s.C.append([x,y,r,w])
    def arc(s,x,y,r,a,b,w=2):
        s.d.arc([(x-r-w/2)*S,(y-r-w/2)*S,(x+r+w/2)*S,(y+r+w/2)*S],a,b,fill=0,width=round(w*S)); s.A.append([x,y,r,a,b,w])
    def text(s,x,y,t,size=22,rot=0):
        f=ImageFont.truetype('arial.ttf',size*S); b=f.getbbox(t); m=Image.new('L',(b[2]+8,b[3]+8),0); ImageDraw.Draw(m).text((4,4),t,font=f,fill=255); m=m.rotate(rot,expand=True)
        s.im.paste(0,(round(x*S-m.width/2),round(y*S-m.height/2)),m); s.T.append([x,y,m.width/S,m.height/S])
    def arrow(s,x,y,a,n=14):
        p=[(x*S,y*S)]+[((x-n*math.cos(a)+q*n*.18*math.sin(a))*S,(y-n*math.sin(a)-q*n*.18*math.cos(a))*S) for q in(1,-1)]; s.d.polygon(p,fill=0)
    def dim(s,x0,y0,x1,y1,t,w=1.5):
        a=math.atan2(y1-y0,x1-x0); s.line(x0,y0,x1,y1,w,'dim'); s.arrow(x1,y1,a); s.arrow(x0,y0,a+math.pi)
        mx,my=(x0+x1)/2,(y0+y1)/2; s.text(mx+16*math.sin(a),my-16*math.cos(a),t,20,-math.degrees(a))
    def hatch(s,x0,y0,x1,y1,step=12,w=1.5,sg=1,holes=()):
        c=x0-(y1-y0)
        while c<x1:
            c+=step; a=max(x0,c); b=min(x1,c+(y1-y0))
            if b-a<4: continue
            f=lambda x:(y1-(x-c)) if sg>0 else (y0+(x-c)); s.line(a,f(a),b,f(b),w,'hatch')
    def save(s,n,seed=1):
        g=s.im.resize((s.w,s.h),Image.BOX); g.convert('RGB').save(n+'.png'); json.dump(dict(L=s.L,C=s.C,A=s.A,T=s.T),open(n+'.json','w'))
        r=np.random.default_rng(seed); a=np.asarray(g.filter(ImageFilter.GaussianBlur(.75)),float); H,W=a.shape; yy,xx=np.mgrid[0:H,0:W]
        paper=236-22*(xx/W)-10*np.sin(yy/H*3); ink=48+18*r.standard_normal((H//8+1,W//8+1)).repeat(8,0).repeat(8,1)[:H,:W]
        a=ink+(paper-ink)*(a/255)+r.normal(0,5,(H,W)); Image.fromarray(np.clip(a,0,255).astype('uint8')).convert('RGB').save(n+'_scan.jpg',quality=82)
# 1 machine part: front view and hatched section
d=D(1600,1100)
d.line(30,30,1570,30,3);d.line(1570,30,1570,1070,3);d.line(1570,1070,30,1070,3);d.line(30,1070,30,30,3)
d.line(150,250,650,250,3);d.line(650,250,650,750,3);d.line(650,750,150,750,3);d.line(150,750,150,250,3)
d.circle(400,500,170,3);d.circle(400,500,90,3)
for i in range(6):
    a=math.radians(60*i+30); d.circle(400+130*math.cos(a),500+130*math.sin(a),16,2)
for x,y in((200,300),(600,300),(200,700),(600,700)): d.circle(x,y,22,3); d.dash(x-36,y,x+36,y);d.dash(x,y-36,x,y+36)
d.dash(110,500,690,500);d.dash(400,210,400,790)
d.line(150,760,150,860,1.5,'ext');d.line(650,760,650,860,1.5,'ext');d.dim(150,845,650,845,'250');d.line(660,250,760,250,1.5,'ext');d.line(660,750,760,750,1.5,'ext');d.dim(745,750,745,250,'250')
d.dim(400,500,400+170*math.cos(-.7),500+170*math.sin(-.7),'R85')
X=900
d.line(X,250,X+200,250,3);d.line(X+200,250,X+200,410,3);d.line(X+200,410,X+420,410,3);d.line(X+420,410,X+420,590,3);d.line(X+420,590,X+200,590,3);d.line(X+200,590,X+200,750,3);d.line(X+200,750,X,750,3);d.line(X,750,X,250,3)
d.line(X,440,X+420,440,3);d.line(X,560,X+420,560,3);d.hatch(X,250,X+200,410);d.hatch(X,590,X+200,750)
d.dash(X-40,500,X+460,500);d.dim(X,800,X+200,800,'100');d.dim(X,860,X+420,860,'210')
d.text(400,170,'FRONT VIEW',30);d.text(X+200,170,'SECTION A-A',30)
d.line(1050,940,1570,940,2);d.line(1050,940,1050,1070,2);d.line(1050,1005,1570,1005,2);d.line(1310,940,1310,1070,2)
d.text(1180,972,'FLANGE BLOCK',22);d.text(1440,972,'SCALE 1:2',22);d.text(1180,1037,'STEEL S355',22);d.text(1440,1037,'SHEET 1 / 3',22)
d.save('part')
# 2 floor plan
d=D(1600,1200); W=10
def wall(x0,y0,x1,y1):
    n=math.hypot(x1-x0,y1-y0); u,v=-(y1-y0)/n*W/2,(x1-x0)/n*W/2; d.line(x0+u,y0+v,x1+u,y1+v,2.5,'wall');d.line(x0-u,y0-v,x1-u,y1-v,2.5,'wall')
wall(200,205,1300,205);wall(200,995,1300,995);wall(205,200,205,1000);wall(1295,200,1295,1000)
wall(700,210,700,420);wall(700,520,700,990);wall(210,600,420,600);wall(510,600,695,600);wall(705,640,980,640);wall(1070,640,1290,640)
d.arc(700,520,100,270,360,1.5);d.line(700,520,800,520,2);d.arc(420,600,90,0,90,1.5);d.line(420,600,420,690,2);d.arc(980,640,90,0,90,1.5);d.line(980,640,980,730,2)
for x in(330,900): d.line(x,205,x+180,205,1.5,'window')
d.line(760,240,1240,240,2);d.line(1240,240,1240,300,2);d.line(1240,300,760,300,2);d.line(760,300,760,240,2);d.circle(860,270,18,1.5);d.circle(920,270,18,1.5)
for i in range(9): d.line(240+i*30,820,240+i*30,970,1.5,'stairs')
d.line(240,820,480,820,1.5);d.line(240,970,480,970,1.5);d.line(250,895,470,895,1.5);d.arrow(470,895,0)
d.text(440,400,'LIVING ROOM',32);d.text(440,440,'24.5 m2',24);d.text(1000,440,'KITCHEN',32);d.text(1000,480,'18.0 m2',24);d.text(560,760,'HALL',32);d.text(1000,840,'BEDROOM',32)
d.line(205,150,205,190,1.5,'ext');d.line(700,150,700,190,1.5,'ext');d.line(1295,150,1295,190,1.5,'ext');d.dim(205,160,700,160,'4950');d.dim(700,160,1295,160,'5950')
d.line(1310,205,1400,205,1.5,'ext');d.line(1310,995,1400,995,1.5,'ext');d.dim(1385,995,1385,205,'7900')
d.save('plan')
# 3 gear / dense: many circles, cross hatch, thin lines
d=D(1200,1000)
d.circle(420,480,330,2.5);d.circle(420,480,300,1.5);d.circle(420,480,110,2.5);d.circle(420,480,70,2.5)
for i in range(36):
    a=math.radians(10*i); d.line(420+300*math.cos(a),480+300*math.sin(a),420+330*math.cos(a),480+330*math.sin(a),2)
for i in range(6):
    a=math.radians(60*i); 
    for s in(-1,1): b=a+s*.13; c=a+s*.05; d.line(420+110*math.cos(b),480+110*math.sin(b),420+300*math.cos(c),480+300*math.sin(c),2)
d.line(860,150,1120,150,2.5);d.line(1120,150,1120,450,2.5);d.line(1120,450,860,450,2.5);d.line(860,450,860,150,2.5);d.hatch(860,150,1120,450,14,1.5,1);d.hatch(860,150,1120,450,14,1.5,-1)
d.line(860,560,1120,560,2.5);d.line(1120,560,1120,820,2.5);d.line(1120,820,860,820,2.5);d.line(860,820,860,560,2.5);d.hatch(860,560,1120,820,8,1.2,1)
d.text(990,120,'MESH',24);d.text(990,535,'SECTION',24);d.text(420,900,'Z = 36   M = 2.5',30);d.dash(60,480,780,480);d.dash(420,120,420,840)
d.save('gear')
