# Pretends to be the Bluetooth file service, so transfers can be tested without a phone.
# Run on a private bus only:  dbus-run-session -- python3 tests/fake_obexd.py
import os
from gi.repository import Gio, GLib
X='''<node><interface name="org.bluez.obex.Client1"><method name="CreateSession"><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method><method name="RemoveSession"><arg type="o" direction="in"/></method></interface>
<interface name="org.bluez.obex.AgentManager1"><method name="RegisterAgent"><arg type="o" direction="in"/></method></interface>
<interface name="org.bluez.obex.ObjectPush1"><method name="SendFile"><arg type="s" direction="in"/><arg type="o" direction="out"/><arg type="a{sv}" direction="out"/></method></interface>
<interface name="org.bluez.obex.Transfer1"><method name="Cancel"/><property name="Name" type="s" access="read"/><property name="Size" type="t" access="read"/><property name="Session" type="o" access="read"/></interface><interface name="org.bluez.obex.Session1"><property name="Destination" type="s" access="read"/></interface></node>'''
I={i.name:i for i in Gio.DBusNodeInfo.new_for_xml(X).interfaces}; n=0
b=Gio.bus_get_sync(Gio.BusType.SESSION)
def prog(path, ok):
    st=[0]
    def t():
        st[0]+=250; d={"Transferred":GLib.Variant("t",st[0]),"Status":GLib.Variant("s","active" if st[0]<1000 else ("complete" if ok else "error"))}
        b.emit_signal(None,path,"org.freedesktop.DBus.Properties","PropertiesChanged",GLib.Variant("(sa{sv}as)",("org.bluez.obex.Transfer1",d,[]))); return st[0]<1000
    GLib.timeout_add(200,t)
def m(conn,snd,path,ifc,meth,par,inv):
    global n; a=par.unpack(); print("mock",meth,a,flush=True)
    if meth=="CreateSession": inv.return_value(GLib.Variant("(o)",("/s1",)))
    elif meth=="SendFile":
        n+=1; p=f"/s1/t{n}"; b.register_object(p,I["org.bluez.obex.Transfer1"],m,g,None)
        inv.return_value(GLib.Variant("(oa{sv})",(p,{"Size":GLib.Variant("t",1000)}))); prog(p,"bad" not in a[0])
    elif meth=="RegisterAgent":
        inv.return_value(None)
        for k in (1,2,3): b.register_object(f"/in{k}",I["org.bluez.obex.Transfer1"],m,g,None)
        def push(k):
            def removed(): b.emit_signal(None,"/","org.freedesktop.DBus.ObjectManager","InterfacesRemoved",GLib.Variant("(oas)",(f"/in{k}",["org.bluez.obex.Transfer1"])))
            def d(c,r):
                try: v=c.call_finish(r).unpack()[0]
                except GLib.Error as e: print("mock push",k,"rejected",flush=True); return removed()
                root=os.path.join(GLib.get_user_cache_dir(),"obexd")+"/"
                ok=os.path.realpath(v).startswith(os.path.realpath(root)+"/") and "/" not in v[len(root):]
                print("mock push",k,"path allowed:",ok,flush=True)
                if not ok: return removed()
                open(v,"wb").write(b"x"*1000)
                if k==2: return removed()          # connection drops, no status sent
                prog(f"/in{k}",True); GLib.timeout_add(900,lambda: removed() and False)
            b.call(snd,a[0],"org.bluez.obex.Agent1","AuthorizePush",GLib.Variant("(o)",(f"/in{k}",)),None,0,60000,None,d); return False
        for k,t in ((1,4000),(2,8000),(3,12000)): GLib.timeout_add(t,push,k)
    else: inv.return_value(None)
def g(conn,snd,path,ifc,prop): return {"Name":GLib.Variant("s","../../.ssh/evil photo.jpg"),"Size":GLib.Variant("t",1000),"Session":GLib.Variant("o","/sess"),"Destination":GLib.Variant("s","00:11:22:33:44:55")}[prop]
b.register_object("/sess",I["org.bluez.obex.Session1"],m,g,None)
b.register_object("/org/bluez/obex",I["org.bluez.obex.Client1"],m,None,None); b.register_object("/org/bluez/obex",I["org.bluez.obex.AgentManager1"],m,None,None); b.register_object("/s1",I["org.bluez.obex.ObjectPush1"],m,None,None)
Gio.bus_own_name_on_connection(b,"org.bluez.obex",0,None,None); GLib.MainLoop().run()
