"""Trusted synthetic rendering probe. Does NOT bypass the app sandbox for user documents.

Runs the locally installed LibreOffice on three documents generated in this very
process. Takes no document/path arguments; no real data, profiles or network.
This verifies actual page rendering, separately from availability of OS sandbox.
"""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from docx import Document
from pptx import Presentation
import openpyxl


def make_fixtures(base):
    """Create only the three known synthetic inputs in an empty test directory."""
    assert base.is_dir() and not any(base.iterdir())
    token="Evalvium local synthetic sample"
    doc=Document();doc.add_paragraph(token+" Writer");doc.save(base/"writer.docx")
    wb=openpyxl.Workbook();wb.active["A1"]=token+" Calc";wb.active.column_dimensions["A"].width=60;wb.active.print_area="A1:A1";wb.save(base/"calc.xlsx")
    deck=Presentation();slide=deck.slides.add_slide(deck.slide_layouts[0]);slide.shapes.title.text=token+" Impress"
    # The stock python-pptx template contains an unrelated binary printer-driver snapshot.
    # This fixture is deliberately a passive presentation; binary-bearing files must refuse.
    for rel in list(deck.part.rels.values()):
        if rel.reltype.endswith("/printerSettings"):
            deck.part.drop_rel(rel.rId)
    deck.save(base/"impress.pptx")


def main():
    soffice = shutil.which("soffice") or shutil.which("libreoffice")
    pdftotext = shutil.which("pdftotext")
    if not soffice or not pdftotext:
        raise SystemExit("Install LibreOffice and Poppler to run this synthetic probe")
    with tempfile.TemporaryDirectory(prefix="evalvium-synthetic-") as tmp:
        base=Path(tmp); cache=base/"cache";cache.mkdir(); env=dict(os.environ,MAX_CONCURRENCY="1",SAL_DISABLE_OPENCL="1",SAL_USE_VCLPLUGIN="svp",HOME=tmp,XDG_CONFIG_HOME=tmp,XDG_CACHE_HOME=str(cache),TMPDIR=tmp); token="Evalvium local synthetic sample"
        sources=base/"fixtures";sources.mkdir(); make_fixtures(sources)
        for stem,ext,program in [("writer","docx","writer"),("impress","pptx","impress"),("calc","xlsx","calc")]:
            source=sources/(stem+"."+ext);before=hashlib.sha256(source.read_bytes()).digest()
            subprocess.run([soffice,"-env:UserInstallation="+(base/(stem+"-profile")).as_uri(),"--headless","--nodefault","--nologo","--norestore","--nofirststartwizard","--convert-to","pdf:"+program+"_pdf_Export","--outdir",str(base),str(source)],check=True,timeout=120,env=env,stdout=subprocess.DEVNULL)
            out=base/(stem+".pdf");pdf=out.read_bytes()
            text=subprocess.check_output([pdftotext,str(out),"-"],timeout=10).decode()
            assert pdf.startswith(b"%PDF-") and b"%%EOF" in pdf[-100:] and token in " ".join(text.split())
            assert hashlib.sha256(source.read_bytes()).digest()==before
            print(f"{ext.upper()} -> actual {program.title()} PDF: visible text verified; source unchanged ({len(pdf)} B)")


if __name__=="__main__":
    main()
