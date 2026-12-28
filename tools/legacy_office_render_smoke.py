"""Render only repository-owned synthetic fixtures, never a user path. This tests
LibreOffice layout output, not the native app sandbox or an installed MS Office."""
import argparse
import hashlib
import shutil
import subprocess
import tempfile
from pathlib import Path
import xml.etree.ElementTree as ET


def run(office):
    root=Path(__file__).parent / "fixtures" / "legacy-office"
    cases=[("assignment","doc","docx","Office Open XML Text",["Материал","Партия","Фанера","Опытная"]),
           ("calculation","xls","xlsx","Calc MS Excel 2007 XML",["7","87.5","партия"]),
           ("conclusion","ppt","pptx","Impress MS PowerPoint 2007 XML",["Ход","вычисления","Вывод","рубли."])]
    with tempfile.TemporaryDirectory(prefix="ev-synthetic-layout-") as temp:
        t=Path(temp)
        def convert(src,fmt,dest):
            dest.mkdir(exist_ok=True)
            out=dest/(src.stem+"."+fmt.split(":")[0])
            assert not out.exists()
            subprocess.run([office,"-env:UserInstallation="+(t/"profile").as_uri(),"--headless","--nodefault","--nologo","--norestore","--convert-to",fmt,"--outdir",str(dest),str(src)],timeout=120,check=True)
            assert out.is_file() and out.stat().st_size>100
            return out
        for name,old,new,fil,tokens in cases:
            original=root/f"{name}.{old}";before=hashlib.sha256(original.read_bytes()).digest()
            modern=convert(original,new+":"+fil,t/"modern")
            page_counts=[]
            for source in [original,modern]:
                pdf=convert(source,"pdf",t/source.suffix[1:]);raw=pdf.read_bytes()
                assert raw.startswith(b"%PDF-") and b"%%EOF" in raw[-100:]
                xml=ET.fromstring(subprocess.check_output(["pdftotext","-bbox",str(pdf),"-"],timeout=20))
                words={e.text.replace(",","."):(float(e.attrib["xMin"]),float(e.attrib["yMin"]))
                    for e in xml.findall(".//{*}word") if e.text}
                assert all(k in words for k in tokens),(source.suffix,tokens,words)
                if old=="doc":
                    a,b,c,d=[words[k] for k in tokens]
                    assert abs(a[1]-b[1])<2 and abs(c[1]-d[1])<2 and b[0]-a[0]>25 and c[1]>a[1]
                page_counts.append(len(xml.findall(".//{*}page")))
                print(source.suffix,": rendered page count =",page_counts[-1],"; fixture values and layout checks passed")
            assert page_counts[0]==page_counts[1] and hashlib.sha256(original.read_bytes()).digest()==before


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("--soffice",default=shutil.which("soffice") or shutil.which("libreoffice"));a=p.parse_args()
    if not a.soffice or not shutil.which("pdftotext"):raise SystemExit("Install LibreOffice (Writer/Calc/Impress) and Poppler")
    run(a.soffice)
