"""Generate only synthetic Office artifacts (no real submissions, no executable OLE)."""
from copy import deepcopy
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED
from lxml import etree as E
from pptx import Presentation
from pptx.util import Inches, Pt
from pptx.dml.color import RGBColor
from docx import Document
from PIL import Image, ImageDraw

OUT = Path(__file__).with_name("tables.pptx")
R="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
A="http://schemas.openxmlformats.org/drawingml/2006/main"
P="http://schemas.openxmlformats.org/presentationml/2006/main"
MC="http://schemas.openxmlformats.org/markup-compatibility/2006"
NS={"a":A,"p":P,"r":R}
def tag(ns,k):return "{%s}%s"%(ns,k)
def normal(b):
    ans=BytesIO()
    with ZipFile(b) as src, ZipFile(ans,"w") as dst:
        for path in sorted(src.namelist()):
            dst.writestr(ZipInfo(path,(2020,1,1,0,0,0)),src.read(path),compress_type=ZIP_DEFLATED)
    ans.seek(0)
    return ans
prs=Presentation(); prs.slide_width,prs.slide_height= Inches(12), Inches(6.75)
def slide(name):
    s=prs.slides.add_slide(prs.slide_layouts[6])
    hdr=s.shapes.add_textbox(Inches(.8),Inches(.27),Inches(10),Inches(.65))
    hdr.text_frame.text=name
    return s
s=slide("Синтетическая сравнительная таблица")
frame=s.shapes.add_table(6,8, Inches(.65), Inches(1.05), Inches(10.2), Inches(4.85))
table=frame.table
for j,w in enumerate([1.7,1.,1.5,1.3,1.1,1.45,1.15,1.]):table.columns[j].width= Inches(w)
for i,h in enumerate([0.72,.91,.72,.72,.93,.85]):table.rows[i].height=Inches(h)
for i in range(6):
    for j in range(8):
        cell=table.cell(i,j); cell.text=(f"Criteria {j+1}" if not i else f"Item {i}.{j+1}")
        cell.margin_left=Pt(3);cell.margin_right=Pt(3);cell.margin_top=Pt(2);cell.margin_bottom=Pt(2)
        r=cell.text_frame.paragraphs[0].runs[0];r.font.name="Arial";r.font.size=Pt(12)
        r.font.bold=(i==0)
        if i==0: cell.fill.solid();cell.fill.fore_color.rgb=RGBColor.from_string("D4DAE4")
        if i==1:
            r.font.color.rgb=RGBColor.from_string("21417A")
            hi=E.SubElement(r._r.get_or_add_rPr(),tag(A,"highlight")); E.SubElement(hi,tag(A,"srgbClr"),val="FFFF00")
        pr=cell._tc.get_or_add_tcPr()
        for side in ["lnL","lnR","lnT","lnB"]:
            ln=E.SubElement(pr,tag(A,side),w="19050");fill=E.SubElement(ln,tag(A,"solidFill"))
            E.SubElement(fill,tag(A,"srgbClr"),val="455668")
table.cell(3,0).merge(table.cell(4,1))
table.cell(2,7)._tc.set("hMerge","0")
group=s.shapes.add_group_shape([frame]);group.rotation=1.5
s.shapes.add_group_shape([group])
# The OLE package has actual harmless content (not executed/read). Its embedded raster itself
# is generated from a table. An icon does not imply access to the contents of the package.
doc=Document(); t=doc.add_table(rows=2,cols=2);t.cell(0,0).text="NOT SLIDE TEXT"
db=BytesIO();doc.save(db);db=normal(db)
im=Image.new("RGB",(640,180),"white");dr=ImageDraw.Draw(im)
for i in range(3):
    for j in range(4):
        x,y=j*160,i*60;dr.rectangle((x,y,x+159,y+59),fill="#d4dae4" if i==0 else "white",outline="#36475a",width=2)
        dr.text((x+10,y+12),f"{'Criterion' if i==0 else 'Item'} {i}.{j}",fill="#202020")
ib=BytesIO();im.save(ib,"PNG");picbytes=ib.getvalue()
for variant in ["cache","icon","missing","metafile","outer fallback","external","ambiguous","wrong type"]:
    s=slide(variant)
    if variant=="outer fallback":
        # The unsupported MC choice and fallback must never both be shown.
        f=s.shapes.add_table(1,1, Inches(1), Inches(1), Inches(6), Inches(2));f.table.cell(0,0).text="Fallback cell"
        orig=f._element;parent=orig.getparent();ac=E.Element(tag(MC,"AlternateContent"),nsmap={"mc":MC,"ext":"urn:synthetic"})
        choice=E.SubElement(ac,tag(MC,"Choice"),Requires="ext"); cp=deepcopy(orig);gd=cp.find("a:graphic/a:graphicData",NS)
        for child in list(gd):gd.remove(child)
        gd.set("uri","urn:synthetic");E.SubElement(gd,"{urn:synthetic}object");choice.append(cp)
        fb=E.SubElement(ac,tag(MC,"Fallback"));parent.replace(orig,ac);fb.append(orig);continue
    frame=s.shapes.add_ole_object(BytesIO(db.getvalue()),"Word.Document.12", Inches(1), Inches(1.1),
        Inches(9), Inches(2.5),BytesIO(picbytes), Inches(9), Inches(2.5))
    ole=frame._element.find(".//p:oleObj",NS);ole.set("showAsIcon","1" if variant=="icon" else "0")
    if variant=="missing":ole.remove(ole.find("p:pic",NS))
    if variant=="cache":
        pic=ole.find("p:pic",NS);ac=E.Element(tag(MC,"AlternateContent"),nsmap={"mc":MC,"ext":"urn:synthetic"})
        choice=E.SubElement(ac,tag(MC,"Choice"),Requires="ext");E.SubElement(choice,"{urn:synthetic}object");fb=E.SubElement(ac,tag(MC,"Fallback"))
        ole.replace(pic,ac);fb.append(pic)
buf=BytesIO();prs.save(buf)
with ZipFile(buf) as src:
    files={p:src.read(p) for p in src.namelist()}
# Concrete, file-defined table style; built-in GUID profiles alone are not supplied artwork.
styles=E.fromstring(files["ppt/tableStyles.xml"]);sty=E.SubElement(styles,tag(A,"tblStyle"),styleId=styles.get("def"),styleName="Synthetic")
for key,rgb in [("wholeTbl","FFFAF1"),("band1H","E6EDF5"),("band2H","E8F4EC")]:
    region=E.SubElement(sty,tag(A,key))
    cell=E.SubElement(region,tag(A,"tcStyle"));fill=E.SubElement(cell,tag(A,"fill"))
    solid=E.SubElement(fill,tag(A,"solidFill"));E.SubElement(solid,tag(A,"srgbClr"),val=rgb)
files["ppt/tableStyles.xml"]=E.tostring(styles,encoding="UTF-8",xml_declaration=True)
# Keep a table in an inner MC branch as well as an outer MC graphic frame.
s1=E.fromstring(files["ppt/slides/slide1.xml"]);gd=s1.find(".//a:graphicData",NS);tb=gd.find("a:tbl",NS)
ac=E.Element(tag(MC,"AlternateContent"),nsmap={"mc":MC,"ext":"urn:synthetic"})
choice=E.SubElement(ac,tag(MC,"Choice"),Requires="ext");E.SubElement(choice,"{urn:synthetic}placeholder")
fb=E.SubElement(ac,tag(MC,"Fallback"));gd.replace(tb,ac);fb.append(tb)
files["ppt/slides/slide1.xml"]=E.tostring(s1,encoding="UTF-8",xml_declaration=True)
for slide_no,variant in [(5,"metafile"),(7,"external"),(8,"ambiguous"),(9,"wrong type")]:
    p=f"ppt/slides/_rels/slide{slide_no}.xml.rels";rt=E.fromstring(files[p])
    el=next(e for e in rt if e.get("Type")==R+"/image")
    if variant=="metafile":
        el.set("Target","../media/unavailable.emf");files["ppt/media/unavailable.emf"]=b"unsupported synthetic stream; do not replay"
    if variant=="external":el.set("TargetMode","External");el.set("Target","https://invalid.example/never")
    if variant=="ambiguous":rt.append(deepcopy(el))
    if variant=="wrong type":el.set("Type",R+"/oleObject")
    files[p]=E.tostring(rt,xml_declaration=True,encoding="UTF-8")
ct=E.fromstring(files["[Content_Types].xml"]);E.SubElement(ct,tag(ct.nsmap[None],"Default"),Extension="emf",ContentType="image/x-emf")
files["[Content_Types].xml"]=E.tostring(ct,encoding="UTF-8",xml_declaration=True)
with ZipFile(OUT,"w") as dst:
    for p in sorted(files):
        dst.writestr(ZipInfo(p,(2020,1,1,0,0,0)),files[p],compress_type=ZIP_DEFLATED)
