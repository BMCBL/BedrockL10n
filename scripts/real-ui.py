"""Drive ONLY the isolated application process saved by the local fixture script."""
import ctypes,sys,time
from ctypes import wintypes as W
from pathlib import Path
from PIL import ImageGrab
root=Path(__file__).resolve().parent.parent/"target/real-ui"
pid=int((root/"pid.txt").read_text(encoding="utf-8-sig"))
u=ctypes.WinDLL("user32");dwm=ctypes.WinDLL("dwmapi");u.SetProcessDPIAware()
def window():
 h=[]
 @ctypes.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
 def visit(hwnd,_):
  owner=W.DWORD();u.GetWindowThreadProcessId(hwnd,ctypes.byref(owner))
  if owner.value==pid and u.IsWindowVisible(hwnd):
   buf=ctypes.create_unicode_buffer(512);u.GetWindowTextW(hwnd,buf,512);r=W.RECT();u.GetWindowRect(hwnd,ctypes.byref(r))
   if r.right-r.left>50 and r.bottom-r.top>40:h.append((hwnd,buf.value,r))
  return True
 u.EnumWindows(visit,0);return h
def main():
 h=[x for x in window() if x[1]=="BMCBL"]
 if not h:raise RuntimeError("isolated BMCBL UI not found")
 return h[0][0]
def foreground(hwnd):
 u.ShowWindow(hwnd,9);u.SetForegroundWindow(hwnd);time.sleep(.3)
 owner=W.DWORD();u.GetWindowThreadProcessId(u.GetForegroundWindow(),ctypes.byref(owner))
 if owner.value!=pid:raise RuntimeError("foreground does not belong to isolated test process")
def bounds(h):
 r=W.RECT()
 if dwm.DwmGetWindowAttribute(h,9,ctypes.byref(r),ctypes.sizeof(r)):u.GetWindowRect(h,ctypes.byref(r))
 return r
def shot(name):
 h=main();foreground(h);time.sleep(.35);r=bounds(h);p=root/"screens"/(name+".png");p.parent.mkdir(exist_ok=True)
 im=ImageGrab.grab((r.left,r.top,r.right,r.bottom),all_screens=True);im.save(p);print(p,im.size,(r.left,r.top),flush=True)
def click(x,y):
 h=main();foreground(h);r=bounds(h);owner=W.DWORD()
 u.SetCursorPos(r.left+int(x),r.top+int(y));u.GetWindowThreadProcessId(u.WindowFromPoint(W.POINT(r.left+int(x),r.top+int(y))),ctypes.byref(owner))
 if owner.value!=pid:raise RuntimeError("click point not isolated UI")
 u.mouse_event(0x0002,0,0,0,0);time.sleep(.04);u.mouse_event(0x0004,0,0,0,0);time.sleep(.45)
def type_text(value, clear=True, hwnd=None):
 # Send Unicode text directly; do not touch the user's clipboard.
 foreground(hwnd or main())
 class KEYBDINPUT(ctypes.Structure):
  _fields_=[("wVk",W.WORD),("wScan",W.WORD),("dwFlags",W.DWORD),("time",W.DWORD),("dwExtraInfo",ctypes.c_size_t)]
 class MOUSEINPUT(ctypes.Structure):
  _fields_=[("dx",W.LONG),("dy",W.LONG),("mouseData",W.DWORD),("dwFlags",W.DWORD),("time",W.DWORD),("dwExtraInfo",ctypes.c_size_t)]
 class U(ctypes.Union):_fields_=[("ki",KEYBDINPUT),("mi",MOUSEINPUT)]
 class INPUT(ctypes.Structure):_fields_=[("type",W.DWORD),("u",U)]
 def send(vk=0,scan=0,flags=0):
  owner=W.DWORD();u.GetWindowThreadProcessId(u.GetForegroundWindow(),ctypes.byref(owner))
  if owner.value!=pid:raise RuntimeError("focus left isolated app")
  i=INPUT(1,U(ki=KEYBDINPUT(vk,scan,flags,0,0)));assert u.SendInput(1,ctypes.byref(i),ctypes.sizeof(i))==1
 if clear:send(0x11);send(0x41);send(0x41,flags=2);send(0x11,flags=2)
 b=value.encode("utf-16-le")
 for i in range(0,len(b),2):
  code=int.from_bytes(b[i:i+2],"little");send(scan=code,flags=4);send(scan=code,flags=6);time.sleep(.012)
 time.sleep(.45)
args=sys.argv[1:]
while args:
 act=args.pop(0)
 if act=="shot":shot(args.pop(0))
 elif act=="click":click(args.pop(0),args.pop(0))
 elif act=="paste":type_text(args.pop(0))
 elif act=="append":type_text(args.pop(0),clear=False)
 elif act=="dialog_pick":
  path=args.pop(0);ds=[h for h,t,r in window() if t.startswith("BMCBL · ") or t in ("打开","Open","选择文件夹","Select Folder","另存为","Save As","保存","Save")]
  if len(ds)!=1:raise RuntimeError("expected unique owned file dialog")
  h=ds[0];foreground(h)
  u.keybd_event(0x12,0,0,0);u.keybd_event(0x4E,0,0,0);u.keybd_event(0x4E,0,2,0);u.keybd_event(0x12,0,2,0);time.sleep(.25)
  type_text(path,hwnd=h)
  owner=W.DWORD();u.GetWindowThreadProcessId(u.GetForegroundWindow(),ctypes.byref(owner))
  if owner.value!=pid:raise RuntimeError("dialog no longer focused")
  u.keybd_event(0x0D,0,0,0);u.keybd_event(0x0D,0,2,0);time.sleep(.7)

 elif act=="dialog_cancel":
  ds=[h for h,t,r in window() if t.startswith("BMCBL · ") or t in ("打开","Open","选择文件夹","Select Folder","另存为","Save As","保存","Save")]
  if len(ds)!=1:raise RuntimeError("expected unique owned file dialog")
  foreground(ds[0]);u.keybd_event(0x1B,0,0,0);u.keybd_event(0x1B,0,2,0);time.sleep(.5)
 elif act=="enter":
  foreground(main());u.keybd_event(0x0D,0,0,0);time.sleep(.06);u.keybd_event(0x0D,0,2,0);time.sleep(.3)
 elif act=="drag":
  x1,y1,x2,y2=map(int,[args.pop(0),args.pop(0),args.pop(0),args.pop(0)])
  h=main();foreground(h);r=bounds(h);owner=W.DWORD()
  for x,y in [(x1,y1),(x2,y2)]:
   u.GetWindowThreadProcessId(u.WindowFromPoint(W.POINT(r.left+x,r.top+y)),ctypes.byref(owner))
   if owner.value!=pid:raise RuntimeError("drag point not isolated UI")
  u.SetCursorPos(r.left+x1,r.top+y1);time.sleep(.12)
  u.mouse_event(2,0,0,0,0)
  try:
   for i in range(1,20):
    x=round(x1+(x2-x1)*i/19);y=round(y1+(y2-y1)*i/19)
    u.SetCursorPos(r.left+x,r.top+y);time.sleep(.022)
  finally:u.mouse_event(4,0,0,0,0)
  time.sleep(.45)
 elif act=="key":
  k=args.pop(0)
  foreground(main())
  keys={"ctrl+s":[0x11,0x53],"ctrl+a":[0x11,0x41],"esc":[0x1b],"up":[0x26],"down":[0x28],"tab":[9],"enter":[0x0d]}
  seq=keys[k]
  for vk in seq:u.keybd_event(vk,0,0,0)
  time.sleep(.06)
  for vk in reversed(seq):u.keybd_event(vk,0,2,0)
  time.sleep(.45)
 elif act=="scroll":
  x,y,steps=map(int,[args.pop(0),args.pop(0),args.pop(0)])
  h=main();foreground(h);r=bounds(h);owner=W.DWORD();u.SetCursorPos(r.left+x,r.top+y);u.GetWindowThreadProcessId(u.WindowFromPoint(W.POINT(r.left+x,r.top+y)),ctypes.byref(owner))
  if owner.value!=pid:raise RuntimeError("scroll point not isolated UI")
  for _ in range(abs(steps)):
   u.mouse_event(0x0800,0,0,120 if steps>0 else -120,0);time.sleep(.07)
  time.sleep(.45)
 elif act=="resize":
  w,h=int(args.pop(0)),int(args.pop(0));hwnd=main();foreground(hwnd)
  class MonitorInfo(ctypes.Structure):
   _fields_=[("cbSize",W.DWORD),("rcMonitor",W.RECT),("rcWork",W.RECT),("flags",W.DWORD)]
  u.MonitorFromWindow.restype=W.HMONITOR
  u.MonitorFromWindow.argtypes=[W.HWND,W.DWORD]
  u.GetMonitorInfoW.argtypes=[W.HMONITOR,ctypes.POINTER(MonitorInfo)]
  info=MonitorInfo();info.cbSize=ctypes.sizeof(info)
  if not u.GetMonitorInfoW(u.MonitorFromWindow(hwnd,2),ctypes.byref(info)):raise RuntimeError("monitor unavailable")
  area=info.rcWork
  x=area.left+max(0,(area.right-area.left-w)//2);y=area.top+max(0,(area.bottom-area.top-h)//2)
  if not u.SetWindowPos(hwnd,0,x,y,w,h,0x0004):raise ctypes.WinError()
  time.sleep(.55)
 elif act=="wait":time.sleep(float(args.pop(0)))
 elif act=="close":u.PostMessageW(main(),0x10,0,0)
 elif act=="windows":
  for h,s,r in window():print(h,s,r.left,r.top,r.right,r.bottom)
 else:raise ValueError(act)
