"""Real application IPC + a synthetic Ollama on the fixed loopback endpoint.
If port 11434 is occupied, abort: never query an existing/user model.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import tempfile
import threading
import sys
import subprocess
from platform_core_smoke import Server

NAME = "nomic-embed-text:latest"
DIGEST = "e"*64
WIRES = []
class Ollama(BaseHTTPRequestHandler):
    def reply(self, body):
        raw = json.dumps(body).encode()
        self.send_response(200); self.send_header("Content-Length", str(len(raw))); self.end_headers(); self.wfile.write(raw)
    def log_message(self, *_): pass
    def do_GET(self):
        assert self.path == "/api/tags"
        self.reply({"models":[{"name":NAME,"size":100_000_000,"digest":DIGEST,"details":{"format":"gguf"}}]})
    def do_POST(self):
        data=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert data["model"]==NAME
        if self.path=="/api/show":
            self.reply({"capabilities":["embedding"],"details":{"format":"gguf"},"model_info":{"general.architecture":"nomic-bert"}})
        else:
            assert self.path=="/api/embed"
            WIRES.append(data)
            self.reply({"model":NAME,"embeddings":[[3.,4.] for _ in data["input"]]})

def run(exe):
    with ThreadingHTTPServer(("127.0.0.1",11434),Ollama) as local, tempfile.TemporaryDirectory() as root:
        worker=threading.Thread(target=local.serve_forever,daemon=True);worker.start()
        home=Path(root); profile=home/"Fixture profile"
        server=Server(exe,home,profile)
        try:
            task=home/"ПР1 Задание.txt";task.write_text("Задание 1. Опишите ход эксперимента.",encoding="utf-8")
            group,term="QA group","1 семестр"
            state=server.call("add_paths",kind="tasks",scope=group,semester=term,paths=[str(task)])
            sid=state["sets"][0]["id"]
            for i in range(3):
                f=home/f"ПР1 Сдача {i}.txt";f.write_text(("Наблюдения показали влияние температуры на итоговую скорость реакции. Во второй серии измерений время сократилось. "*4)+str(i),encoding="utf-8")
                server.call("add_paths",kind="works",group=group,semester=term,code=sid,paths=[str(f)])
        finally:server.stop()
        # Synthetic analogue of Moodle's confirmed author field; the actual
        # submissions, revisions and task set were produced by normal import.
        path=profile/"session.json"; doc=json.loads(path.read_text())
        for i,w in enumerate(doc["works"]):w["student"]=f"Synthetic Student {i}"
        path.write_text(json.dumps(doc,ensure_ascii=False),encoding="utf-8")
        server=Server(exe,home,profile)
        try:
            server.call("set_settings",settings={"onboarded":True,"updates":{"mode":"manual"}})
            ws=server.call("state")["works"]; ids=[w["id"] for w in ws]
            plan=server.call("semantic_plan",id=ids[0]);assert set(ids)=={w["id"] for w in plan["works"]}
            choices=server.call("semantic_models");assert choices["models"]==[{"name":NAME,"digest":DIGEST}]
            args=dict(id=ids[0],work_ids=ids,revisions={w["id"]:w["revision"] for w in plan["works"]},model=NAME,digest=DIGEST)
            server.reject("semantic_compare",**args,confirmed=False);assert not WIRES
            result=server.call("semantic_compare",**args,confirmed=True)
            assert result["compared"]==3 and len(result["pairs"])==3 and all(p["percent"]==100 for p in result["pairs"])
            assert len(WIRES)==1 and "Synthetic Student" not in json.dumps(WIRES)
            assert not any("embedding" in p.name for p in profile.rglob("*"))
            if "--browser" in sys.argv:
                subprocess.run(["node","tools/semantic_compare_ui_smoke.cjs",server.base,ids[0]],check=True,timeout=60)
        finally:server.stop();local.shutdown()
    print("PASS: real import, 3 confirmed synthetic submissions, loopback-only Ollama tags/show/embed, explicit consent, 3 pair comparisons, no persisted vectors.")
if __name__=="__main__":run(Path(sys.argv[1]).absolute())
