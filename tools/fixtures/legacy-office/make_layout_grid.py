"""Generate the eight-column DOC regression case. Only synthetic content."""
import os
import subprocess
import tempfile
from pathlib import Path
from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Inches, Pt


def make(dst):
    doc=Document()
    doc.core_properties.author="Evalvium synthetic test"
    doc.add_paragraph("Сверка оформления DOC")
    table=doc.add_table(rows=3,cols=8)
    table.style="Table Grid"
    for r,row in enumerate(table.rows):
        for c,cell in enumerate(row.cells):
            cell.width=Inches(.85)
            text=(f"Графа {c+1}" if not r else f"Ячейка {r}:{c+1}")
            if r==1 and c==1:text="A | B"
            if r==1 and c==3:text=""
            run=cell.paragraphs[0].add_run(text)
            run.bold=not r;run.font.name="Arial";run.font.size=Pt(10)
            if not r:
                shading=OxmlElement("w:shd");shading.set(qn("w:fill"),"DDEBF7");cell._tc.get_or_add_tcPr().append(shading)
            if r==1 and c==0:cell.add_paragraph("Второй абзац")
    doc.add_paragraph("Конец таблицы.")
    doc.save(dst)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as t:
        p=Path(t);make(p/"layout-grid.docx")
        subprocess.run([os.environ.get("SOFFICE","soffice"),"-env:UserInstallation="+(p/"profile").as_uri(),"--headless","--convert-to","doc:MS Word 97","--outdir",str(p),str(p/"layout-grid.docx")],check=True,timeout=90)
        data=(p/"layout-grid.doc").read_bytes()
        assert data[:8]==bytes.fromhex("D0CF11E0A1B11AE1")
        (Path(__file__).parent/"layout-grid.doc").write_bytes(data)
