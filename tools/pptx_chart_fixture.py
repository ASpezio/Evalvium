#!/usr/bin/env python3
"""Regenerate the small synthetic PPTX regression fixture (python-pptx/lxml)."""
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
from lxml import etree as E
from pptx import Presentation
from pptx.chart.data import CategoryChartData, XyChartData
from pptx.dml.color import RGBColor
from pptx.enum.chart import XL_CHART_TYPE, XL_LABEL_POSITION, XL_LEGEND_POSITION, XL_MARKER_STYLE
from pptx.enum.shapes import MSO_AUTO_SHAPE_TYPE, MSO_CONNECTOR
from pptx.util import Inches, Pt

OUTPUT=Path(__file__).parent/'fixtures'/'pptx-fidelity'/'charts.pptx'
C='http://schemas.openxmlformats.org/drawingml/2006/chart'; A='http://schemas.openxmlformats.org/drawingml/2006/main'; P='http://schemas.openxmlformats.org/presentationml/2006/main'; R='http://schemas.openxmlformats.org/officeDocument/2006/relationships'; CX='http://schemas.microsoft.com/office/drawing/2014/chartex'; MC='http://schemas.openxmlformats.org/markup-compatibility/2006'; PR='http://schemas.openxmlformats.org/package/2006/relationships'; CT='http://schemas.openxmlformats.org/package/2006/content-types'
ns={'c':C,'a':A,'p':P,'r':R,'cx':CX}
q=lambda n,t:f'{{{n}}}{t}'
prs=Presentation();prs.slide_width=Inches(13.333333);prs.slide_height=Inches(7.5)
def rgb(s):return RGBColor.from_string(s)
def slide(title):
    s=prs.slides.add_slide(prs.slide_layouts[6]);t=s.shapes.add_textbox(Inches(.55),Inches(.2),Inches(12.1),Inches(.65))
    t.text_frame.text=title;t.text_frame.paragraphs[0].font.size=Pt(28);t.text_frame.paragraphs[0].font.bold=True
    return s

def chart(s,kind,data,title='',x=.8,y=1.05,w=11.6,h=5.8):
    frame=s.shapes.add_chart(kind,Inches(x),Inches(y),Inches(w),Inches(h),data)
    ch=frame.chart
    ch.has_title=bool(title)
    if title:ch.chart_title.text_frame.text=title
    return frame,ch

def data(cats,name,values):
    d=CategoryChartData();d.categories=cats;d.add_series(name,values);return d

def axes(ch,hi,major,title=''):
    ax=ch.value_axis;ax.minimum_scale=0;ax.maximum_scale=hi;ax.major_unit=major;ax.has_major_gridlines=True
    ax.tick_labels.number_format='0 "₽"';ax.has_title=bool(title)
    if title:ax.axis_title.text_frame.text=title

def fill(series,color):
    series.format.fill.solid();series.format.fill.fore_color.rgb=rgb(color)

s=slide('Синтетическая горизонтальная диаграмма')
_,ch=chart(s,XL_CHART_TYPE.BAR_STACKED,data(['Сектор А','Сектор Б','Сектор В','Сектор Г'],'Оборот',[400,760,1300,1000]))
ch.has_legend=False;fill(ch.series[0],'4472C4');axes(ch,1400,200,'Оборот')

s=slide('Синтетическая круговая диаграмма')
_,ch=chart(s,XL_CHART_TYPE.PIE,data(['Альфа','Бета','Гамма'],'Доли',[15,35,50]),'Распределение')
ch.has_legend=True;ch.legend.position=XL_LEGEND_POSITION.RIGHT
for point,c in zip(ch.series[0].points,['4472C4','ED7D31','70AD47']):point.format.fill.solid();point.format.fill.fore_color.rgb=rgb(c)
ch.plots[0].has_data_labels=True;lab=ch.plots[0].data_labels;lab.show_percentage=True;lab.show_value=False;lab.position=XL_LABEL_POSITION.BEST_FIT

s=slide('График и реальные фигуры-стрелки')
_,ch=chart(s,XL_CHART_TYPE.LINE_MARKERS,data(['2023','2024','2025','2026'],'Показатель',[120,270,480,350]),'Динамика',x=.8,y=1.1,w=11.6,h=5.8)
ch.has_legend=False;axes(ch,600,100,'Значение');ch.series[0].format.line.color.rgb=rgb('4472C4');ch.series[0].marker.style=XL_MARKER_STYLE.DIAMOND
arrow=s.shapes.add_shape(MSO_AUTO_SHAPE_TYPE.RIGHT_ARROW,Inches(7),Inches(1.7),Inches(1.6),Inches(.52));arrow.name='Оранжевая стрелка';arrow.rotation=270;arrow.fill.solid();arrow.fill.fore_color.rgb=rgb('ED7D31');arrow.line.fill.background()
g=s.shapes.add_group_shape();conn=g.shapes.add_connector(MSO_CONNECTOR.STRAIGHT,Inches(2.5),Inches(2),Inches(3.5),Inches(2.9));conn.name='Групповой соединитель';conn.line.color.rgb=rgb('ED7D31');conn.line.width=Pt(3)
E.SubElement(conn._element.find('./p:spPr/a:ln',ns),q(A,'tailEnd'),type='triangle');g.rotation=20

s=slide('Синтетическая точечная диаграмма')
d=XyChartData();ser=d.add_series('Пары X, Y')
for x,y in [(249,500),(78,3000),(946,1200),(563,4500),(680,2100)]:ser.add_data_point(x,y)
_,ch=chart(s,XL_CHART_TYPE.XY_SCATTER_SMOOTH,d,'Числовые координаты')
ch.has_legend=False;axes(ch,5000,1000,'Количество');x=ch.category_axis;x.minimum_scale=0;x.maximum_scale=1600;x.major_unit=400;x.has_title=True;x.axis_title.text_frame.text='Цена';x.tick_labels.number_format='0 "₽"';ch.series[0].marker.style=XL_MARKER_STYLE.DIAMOND;ch.series[0].format.line.color.rgb=rgb('4472C4')

s=slide('Современная иерархическая диаграмма')
frame,_=chart(s,XL_CHART_TYPE.COLUMN_CLUSTERED,data(['Старые данные'],'Заглушка',[999]))
# Actual ChartEx treemap package with the exact selected chartData and a compatibility fallback.
frame.name='Treemap 01'

s=slide('Диаграмма из вложенной книги без кэша')
_,ch=chart(s,XL_CHART_TYPE.BAR_CLUSTERED,data(['Источник А','Источник Б'],'Продажи',[25,65]),'Данные книги');fill(ch.series[0],'008B8B');axes(ch,100,20)

s=slide('Неподдерживаемая логарифмическая шкала')
_,ch=chart(s,XL_CHART_TYPE.COLUMN_CLUSTERED,data(['Категория'],'Значение',[73]),'Логарифмическая шкала')

s=slide('Горизонтальные столбцы с накоплением')
d=data(['Категория А','Категория Б'],'Серия А',[40,-30]);d.add_series('Серия Б',[60,-70]);_,ch=chart(s,XL_CHART_TYPE.BAR_STACKED,d,'Суммы по категориям');ch.has_legend=True;fill(ch.series[0],'4472C4');fill(ch.series[1],'ED7D31')

bio=BytesIO();prs.save(bio)
with ZipFile(bio) as z:files={n:z.read(n) for n in z.namelist()}
xml=lambda p:E.fromstring(files[p]);write=lambda p,r:files.__setitem__(p,E.tostring(r,encoding='UTF-8',xml_declaration=True,standalone=True))
# Make the value grid dashed and category ordering explicit. This is native chart XML.
r=xml('ppt/charts/chart1.xml');v=r.find('.//c:valAx',ns);grid=v.find('c:majorGridlines',ns);sp=E.SubElement(grid,q(C,'spPr'));ln=E.SubElement(sp,q(A,'ln'));E.SubElement(ln,q(A,'prstDash'),val='dash');write('ppt/charts/chart1.xml',r)
# Scatter caches contain true unsorted numerical X coordinates, line and marker styles.
r=xml('ppt/charts/chart4.xml');ser=r.find('.//c:scatterChart/c:ser',ns)
smooth=ser.find('c:smooth',ns)
if smooth is None:smooth=E.SubElement(ser,q(C,'smooth'))
smooth.set('val','1');assert len(ser.findall('c:smooth',ns))==1;write('ppt/charts/chart4.xml',r)
# Replace the dummy native standard chart with a genuine ChartEx and fallback frame.
r=xml('ppt/slides/slide5.xml');st=r.find('.//p:spTree',ns);frm=st.find('p:graphicFrame',ns);idx=st.index(frm);relid=frm.find('.//c:chart',ns).get(q(R,'id'));st.remove(frm)
ac=E.Element(q(MC,'AlternateContent'),nsmap={'mc':MC,'cx':CX});choice=E.SubElement(ac,q(MC,'Choice'),Requires='cx');choice.append(frm)
gd=frm.find('.//a:graphicData',ns);gd.set('uri',CX);old=gd.find('c:chart',ns);gd.remove(old);E.SubElement(gd,q(CX,'chart'),{q(R,'id'):relid});fallback=E.SubElement(ac,q(MC,'Fallback'))
# Native compatibility text placeholder; no fake data in UI or grading.
import copy
placeholder=copy.deepcopy(st.find('p:sp',ns));placeholder.find('.//a:t',ns).text='Эта диаграмма недоступна в вашей версии Excel';fallback.append(placeholder);st.insert(idx,ac);write('ppt/slides/slide5.xml',r)
rels=xml('ppt/slides/_rels/slide5.xml.rels')
for rel in rels:
    if rel.get('Id')==relid:rel.set('Target','../charts/chartEx1.xml');rel.set('Type','http://schemas.microsoft.com/office/2014/relationships/chartEx')
write('ppt/slides/_rels/slide5.xml.rels',rels)
# Unrelated dataId 9 is a deliberate decoy. Real hierarchy/cache indices from 7 only.
chartex=f'''<cx:chartSpace xmlns:cx="{CX}" xmlns:a="{A}"><cx:chartData><cx:data id="9"><cx:numDim type="size"><cx:lvl ptCount="1"><cx:pt idx="0">999</cx:pt></cx:lvl></cx:numDim></cx:data><cx:data id="7"><cx:strDim type="cat"><cx:lvl ptCount="3"><cx:pt idx="0">Альфа</cx:pt><cx:pt idx="1">Бета</cx:pt><cx:pt idx="2">Гамма</cx:pt></cx:lvl><cx:lvl ptCount="3"><cx:pt idx="0">Группа А</cx:pt><cx:pt idx="2">Группа Б</cx:pt></cx:lvl></cx:strDim><cx:numDim type="size"><cx:lvl ptCount="3"><cx:pt idx="0">10</cx:pt><cx:pt idx="1">20</cx:pt><cx:pt idx="2">50</cx:pt></cx:lvl></cx:numDim></cx:data></cx:chartData><cx:chart><cx:title><cx:tx><cx:rich><a:p><a:r><a:t>Группы и оборот</a:t></a:r></a:p></cx:rich></cx:tx><cx:txPr><a:p><a:r><a:t>Группы и оборот</a:t></a:r></a:p></cx:txPr></cx:title><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="treemap"><cx:dataId val="7"/></cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>'''
files['ppt/charts/chartEx1.xml']=chartex.encode();ct=xml('[Content_Types].xml');E.SubElement(ct,q(CT,'Override'),PartName='/ppt/charts/chartEx1.xml',ContentType='application/vnd.ms-office.chartex+xml');write('[Content_Types].xml',ct)
r=xml('ppt/charts/chart6.xml');ser=r.find('.//c:ser',ns)
for local in ['numCache','strCache']:
    for node in ser.findall('.//c:'+local,ns):node.getparent().remove(node)
write('ppt/charts/chart6.xml',r)
r=xml('ppt/charts/chart7.xml');sc=r.find('.//c:valAx/c:scaling',ns);E.SubElement(sc,q(C,'logBase'),val='10');write('ppt/charts/chart7.xml',r)
with ZipFile(OUTPUT,'w',ZIP_DEFLATED) as z:
    for name in sorted(files):z.writestr(name,files[name])
print(OUTPUT)
