#!/usr/bin/env python3
"""Six synthetic charts in an otherwise empty dashboard, plus unsupported/missing parts.
No Excel automation, personal data or external links. Standard and ChartEx OOXML."""
import sys
import zipfile
from xml.sax.saxutils import escape

XDR="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
A="http://schemas.openxmlformats.org/drawingml/2006/main"
C="http://schemas.openxmlformats.org/drawingml/2006/chart"
CX="http://schemas.microsoft.com/office/drawing/2014/chartex"
R="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
MC="http://schemas.openxmlformats.org/markup-compatibility/2006"
S="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
PR="http://schemas.openxmlformats.org/package/2006/relationships"
CT="http://schemas.openxmlformats.org/package/2006/content-types"

def relationships(items):
    return '<Relationships xmlns="'+PR+'">' + ''.join('<Relationship Id="%s" Type="%s" Target="%s"/>'%row for row in items)+'</Relationships>'

def rich(text, prefix="c"):
    return '<{0}:tx><{0}:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{1}</a:t></a:r></a:p></{0}:rich></{0}:tx>'.format(prefix,escape(text))

def title(text,prefix="c"):
    return '<{0}:title>{1}</{0}:title>'.format(prefix,rich(text,prefix))

def pts(items,prefix="c"):
    return ''.join('<{0}:pt idx="{1}"><{0}:v>{2}</{0}:v></{0}:pt>'.format(prefix,i,escape(str(v))) for i,v in enumerate(items))

def ref(tag,col,vals,numeric=False,cache=True):
    typ="num" if numeric else "str"
    return '<c:{0}><c:{1}Ref><c:f>\'Data sheet\'!${2}$2:${2}$6</c:f>{3}</c:{1}Ref></c:{0}>'.format(tag,typ,col,
       '<c:'+typ+'Cache><c:ptCount val="5"/>'+pts(vals)+'</c:'+typ+'Cache>' if cache else "")

def val_axis(pos,label,maxval,unit,id_,cross):
    return '<c:valAx><c:axId val="{0}"/><c:scaling><c:orientation val="minMax"/><c:min val="0"/><c:max val="{1}"/></c:scaling><c:axPos val="{2}"/>{3}<c:numFmt formatCode="#,##0 &quot;₽&quot;" sourceLinked="0"/><c:majorGridlines><c:spPr><a:ln><a:prstDash val="dash"/></a:ln></c:spPr></c:majorGridlines><c:majorUnit val="{4}"/><c:crossAx val="{5}"/></c:valAx>'.format(id_,maxval,pos,title(label),unit,cross)

def cat_axis(pos,reverse=False):
    return '<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="'+('maxMin' if reverse else 'minMax')+'"/></c:scaling><c:axPos val="'+pos+'"/><c:crossAx val="2"/></c:catAx>'

manufacturers=["Альфа","Бета","Гамма","Дельта","Эпсилон"]
countries=["Страна А","","Страна Б","",""]
values=[10,20,30,40,50]
xs=[249,78,946,563,680]
ys=[500,3000,1200,4500,2100]
titles=["01 Круговая","02 ТОП-5","03 Динамика по годам","04 По формам","05 Цена и выручка","06 Страна → производитель → выручка"]

def standard(i,kind):
    pie=kind=="pieChart";scatter=kind=="scatterChart";hbar=i==3
    if scatter:
        cat=ref("xVal","F",xs,True);val=ref("yVal","G",ys,True)
        colors='<c:spPr><a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val="diamond"/><c:size val="6"/><c:spPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></c:spPr></c:marker>'
    else:
        cat=ref("cat","E" if i==2 else "B",list(range(2020,2025)) if i==2 else manufacturers)
        val=ref("val","C",values,True,cache=i!=1)
        colors='<c:spPr><a:solidFill><a:schemeClr val="accent'+str(i%3+1)+'"/></a:solidFill></c:spPr>'
    ser='<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Выручка</c:v></c:tx>'+colors+cat+val+'</c:ser>'
    prefix='<c:barDir val="'+("bar" if hbar else "col")+'"/><c:grouping val="clustered"/>' if kind=="barChart" else '<c:scatterStyle val="smoothMarker"/>' if scatter else ""
    axes=(val_axis("b","Цена",1600,400,1,2)+val_axis("l","Выручка",5000,1000,2,1)) if scatter else "" if pie else (cat_axis("l" if hbar else "b",hbar)+val_axis("b" if hbar else "l","Выручка",60,20,2,1))
    plot='<c:'+kind+'>'+prefix+ser+('' if pie else '<c:axId val="1"/><c:axId val="2"/>')+'</c:'+kind+'>'+axes
    legend='<c:legend><c:legendPos val="b"/></c:legend>' if pie else ""
    return '<c:chartSpace xmlns:c="'+C+'" xmlns:a="'+A+'"><c:chart>'+title(titles[i])+'<c:plotArea>'+plot+'</c:plotArea>'+legend+'</c:chart></c:chartSpace>'

treemap='<cx:chartSpace xmlns:cx="'+CX+'" xmlns:a="'+A+'"><cx:chartData><cx:data id="7"><cx:strDim type="cat"><cx:f>_xlchart.v1.1</cx:f></cx:strDim><cx:numDim type="size"><cx:f>_xlchart.v1.2</cx:f></cx:numDim></cx:data></cx:chartData><cx:chart><cx:title>'+rich(titles[5],"cx")+'<cx:txPr><a:p><a:r><a:t>'+escape(titles[5])+'</a:t></a:r></a:p></cx:txPr></cx:title><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="treemap"><cx:dataId val="7"/><cx:layoutPr><cx:parentLabelLayout val="overlapping"/></cx:layoutPr></cx:series></cx:plotAreaRegion></cx:plotArea><cx:legend pos="t"/></cx:chart></cx:chartSpace>'

def marker(tag,c,r):
    return f'<xdr:{tag}><xdr:col>{c}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:{tag}>'
def frame(i,prefix="c"):
    uri=C if prefix=="c" else CX
    return f'<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{i}" name="Chart {i}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></xdr:xfrm><a:graphic><a:graphicData uri="{uri}"><{prefix}:chart r:id="rId{i}"/></a:graphicData></a:graphic></xdr:graphicFrame>'
def two(i,c,r,prefix="c",body=None):
    return '<xdr:twoCellAnchor>'+marker("from",c,r)+marker("to",c+7,r+12)+(frame(i,prefix) if body is None else body)+'<xdr:clientData/></xdr:twoCellAnchor>'
# In older Excel the fallback is an authored placeholder containing the title.
fallback='<xdr:sp><xdr:txBody><a:p><a:r><a:t>Эта диаграмма недоступна в вашей версии Excel…</a:t></a:r><a:r><a:t>'+escape(titles[5])*2+'</a:t></a:r></a:p></xdr:txBody></xdr:sp>'
alt=two(6,8,28,body='<mc:AlternateContent><mc:Choice Requires="cx">'+frame(6,"cx")+'</mc:Choice><mc:Fallback>'+fallback+'</mc:Fallback></mc:AlternateContent>')
# One-cell & absolute anchors exercise the saved EMU extents as well.
width=7*89*9525;height=12*22*9525
drawings=two(1,0,0)+two(2,8,0)+f'<xdr:oneCellAnchor>{marker("from",0,14)}<xdr:ext cx="{width}" cy="{height}"/>{frame(3)}<xdr:clientData/></xdr:oneCellAnchor>'+f'<xdr:absoluteAnchor><xdr:pos x="{8*89*9525}" y="{14*22*9525}"/><xdr:ext cx="{width}" cy="{height}"/>{frame(4)}<xdr:clientData/></xdr:absoluteAnchor>'+two(5,0,28)+alt
occupied="--occupied" in sys.argv[2:]
if occupied:
    # Old core can reach all six anchors, exposing the independent ChartEx
    # null-model bug even when the data grid happens to reach the final cell.
    drawings=two(1,0,0)+two(2,8,0)+two(3,0,14)+two(4,8,14)+two(5,0,28)+alt
def drawing(body):
    return f'<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}" xmlns:c="{C}" xmlns:cx="{CX}" xmlns:r="{R}" xmlns:mc="{MC}">{body}</xdr:wsDr>'
def inline(col,r,v):
    return f'<c r="{col}{r}" t="inlineStr"><is><t>{escape(v)}</t></is></c>'
def number(col,r,v):
    return f'<c r="{col}{r}"><v>{v}</v></c>'
sheet_rows=[]
for i in range(5):
    r=i+2
    sheet_rows.append(f'<row r="{r}">'+inline("A",r,countries[i])+inline("B",r,manufacturers[i])+number("C",r,values[i])+number("E",r,2020+i)+number("F",r,xs[i])+number("G",r,ys[i])+'</row>')
def sheet(content="",draw=False):
    return f'<worksheet xmlns="{S}" xmlns:r="{R}"><sheetFormatPr defaultRowHeight="16.5" defaultColWidth="12"/><sheetData>{content}</sheetData>'+('<drawing r:id="d"/>' if draw else '')+'</worksheet>'
theme='<a:theme xmlns:a="'+A+'"><a:themeElements><a:clrScheme name="Synthetic">'+''.join(f'<a:accent{i}><a:srgbClr val="{c}"/></a:accent{i}>' for i,c in enumerate(["007F86","ED7D31","70AD47","FFC000","5B9BD5","7030A0"],1))+'</a:clrScheme></a:themeElements></a:theme>'
parts={
    "_rels/.rels":relationships([("rId1",R+"/officeDocument","xl/workbook.xml")]),
    "xl/workbook.xml":f'<workbook xmlns="{S}" xmlns:r="{R}"><sheets><sheet name="Data sheet" sheetId="1" r:id="rId1"/><sheet name="Диаграммы" sheetId="2" r:id="rId2"/><sheet name="Неподдерживаемые" sheetId="3" r:id="rId3"/></sheets><definedNames><definedName name="_xlchart.v1.1" hidden="1">\'Data sheet\'!$A$2:$B$6</definedName><definedName name="_xlchart.v1.2" hidden="1">\'Data sheet\'!$C$2:$C$6</definedName></definedNames></workbook>',
    "xl/_rels/workbook.xml.rels":relationships([(f"rId{i}",R+"/worksheet",f"worksheets/sheet{i}.xml")for i in range(1,4)]+[("theme",R+"/theme","theme/theme1.xml")]),
    "xl/worksheets/sheet1.xml":sheet("".join(sheet_rows)),
    "xl/worksheets/sheet2.xml":sheet('<row r="41"><c r="P41" t="inlineStr"><is><t>Диапазон листа</t></is></c></row>' if occupied else "",draw=True),"xl/worksheets/sheet3.xml":sheet(draw=True),
    "xl/worksheets/_rels/sheet2.xml.rels":relationships([("d",R+"/drawing","../drawings/drawing1.xml")]),
    "xl/worksheets/_rels/sheet3.xml.rels":relationships([("d",R+"/drawing","../drawings/drawing2.xml")]),
    "xl/drawings/drawing1.xml":drawing(drawings),
    "xl/drawings/_rels/drawing1.xml.rels":relationships([(f"rId{i}",R+"/chart",f"../charts/chart{i}.xml")for i in range(1,6)]+[("rId6","http://schemas.microsoft.com/office/2014/relationships/chartEx","../charts/chartEx1.xml")]),
    "xl/drawings/drawing2.xml":drawing('<mc:AlternateContent><mc:Choice Requires="cx">'+two(7,0,0,"cx")+'</mc:Choice><mc:Fallback>'+two(7,0,0,body=fallback)+'</mc:Fallback></mc:AlternateContent>'+two(8,8,0,"cx")),
    "xl/drawings/_rels/drawing2.xml.rels":relationships([("rId7","http://schemas.microsoft.com/office/2014/relationships/chartEx","../charts/chartEx2.xml"),("rId8","http://schemas.microsoft.com/office/2014/relationships/chartEx","../charts/missing.xml")]),
    "xl/charts/chartEx1.xml":treemap,"xl/charts/chartEx2.xml":treemap.replace('layoutId="treemap"','layoutId="waterfall"').replace(escape(titles[5]),"Unsupported layout"),
    "xl/theme/theme1.xml":theme,
}
for i,kind in enumerate(["pieChart","barChart","lineChart","barChart","scatterChart"]):
    parts[f"xl/charts/chart{i+1}.xml"]=standard(i,kind)
types={"xl/workbook.xml":"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"}
for k in parts:
    if k.startswith("xl/worksheets/sheet"):types[k]="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"
    elif k.startswith("xl/charts/chartEx"):types[k]="application/vnd.ms-office.chartex+xml"
    elif k.startswith("xl/charts/"):types[k]="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"
    elif k.startswith("xl/drawings/drawing"):types[k]="application/vnd.openxmlformats-officedocument.drawing+xml"
    elif k=="xl/theme/theme1.xml":types[k]="application/vnd.openxmlformats-officedocument.theme+xml"
parts["[Content_Types].xml"]=f'<Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'+''.join(f'<Override PartName="/{p}" ContentType="{t}"/>' for p,t in types.items())+'</Types>'
with zipfile.ZipFile(sys.argv[1],"w",zipfile.ZIP_DEFLATED) as z:
    for name,body in sorted(parts.items()):
        z.writestr(name,'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'+body)
