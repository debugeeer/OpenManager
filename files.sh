set -e
mkdir -p files/fold/uno/dentro files/fold/dos files/media/copias in/docs
echo "texto secreto 42" > in/docs/nota.txt; echo hola > "in/龙.txt"; head -c 4000000 /dev/urandom > in/docs/grande.bin
(cd in && 7z a -bso0 -mhe=on -pclave ../files/oculto.7z . && 7z a -bso0 -pclave ../files/visible.7z .)
head -c 300000 /dev/zero > files/fold/uno/a.bin; head -c 200000 /dev/zero > files/fold/uno/dentro/b.bin; head -c 500000 /dev/zero > files/fold/dos/c.bin; echo x > files/fold/suelto.txt
python3 - <<'P'
import random, math
from PIL import Image, ImageDraw, ImageFilter
def scene(seed):
    r=random.Random(seed); im=Image.new("RGB",(1600,1200),tuple(r.randrange(60,200) for _ in range(3))); d=ImageDraw.Draw(im)
    for _ in range(40):
        x,y,s=r.randrange(1600),r.randrange(1200),r.randrange(80,420); d.ellipse((x-s,y-s,x+s,y+s),fill=tuple(r.randrange(256) for _ in range(3)))
    return im.filter(ImageFilter.GaussianBlur(3))
a,b,c=scene(1),scene(2),scene(3)
a.save("files/media/playa.jpg",quality=95); a.resize((800,600)).save("files/media/copias/playa_pequena.jpg",quality=55); a.resize((1000,750)).save("files/media/copias/playa.webp",quality=60)
b.save("files/media/otra.jpg",quality=90); c.save("files/media/tercera.png"); Image.new("RGB",(900,700)).save("files/media/negra.jpg"); Image.new("RGB",(900,700),(3,3,3)).save("files/media/negra2.jpg")
import shutil; shutil.copy("files/media/otra.jpg","files/media/copias/otra_igual.jpg")
P
ffmpeg -v error -f lavfi -i "mandelbrot=s=640x360:r=25" -t 8 -c:v libx264 -pix_fmt yuv420p files/media/viaje.mp4
ffmpeg -v error -i files/media/viaje.mp4 -vf scale=426:240 -c:v libx264 -crf 33 -g 90 files/media/copias/viaje_chico.mp4
ffmpeg -v error -f lavfi -i "testsrc=s=640x360:r=25" -t 8 -c:v libx264 -pix_fmt yuv420p files/media/prueba.mp4
