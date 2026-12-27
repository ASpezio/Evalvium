"""Generate the synthetic discounts assignment used in the documentation captures.

Requires python-docx. This is a new, non-student fixture; no Office automation.
"""
from pathlib import Path
import sys
from docx import Document
from docx.shared import Cm, Pt

doc = Document()
section = doc.sections[0]
section.page_height = Cm(29.7)
section.page_width = Cm(21)
section.top_margin = Cm(1.7)
section.bottom_margin = Cm(1.7)
section.left_margin = Cm(2.0)
section.right_margin = Cm(2.0)
normal = doc.styles["Normal"]
normal.font.name = "Arial"
normal.font.size = Pt(11)
normal.paragraph_format.space_after = Pt(5)
heading = doc.styles["Heading 1"]
heading.font.name = "Arial"
heading.font.size = Pt(12)
heading.paragraph_format.space_before = Pt(9)
heading.paragraph_format.space_after = Pt(5)
doc.add_heading("Практическая работа 1. Скидки и проценты", 0)
doc.add_paragraph("Рассчитайте сумму скидки и итоговую стоимость товара по своему варианту. Запишите ход решения и проверьте результат.")
for idx, goods, price, discount in [
    (1, "Учебный набор", "1 200 руб.", "10 %"),
    (2, "Комплект тетрадей", "800 руб.", "15 %"),
    (3, "Настольный органайзер", "960 руб.", "20 %"),
    (4, "Набор для черчения", "1 500 руб.", "5 %"),
]:
    doc.add_heading(f"Вариант {idx}", 1)
    t = doc.add_table(rows=2, cols=3)
    t.style = "Table Grid"
    for cell, label in zip(t.rows[0].cells, ("Товар", "Исходная цена", "Скидка")):
        cell.paragraphs[0].add_run(label).bold = True
    for cell, label in zip(t.rows[1].cells, (goods, price, discount)):
        cell.text = label
    doc.add_paragraph("1. Рассчитайте сумму скидки.  2. Найдите итоговую стоимость.  3. Объясните расчёт.")
doc.core_properties.title = "Учебное задание: скидки и проценты"
doc.core_properties.author = "Учебный пример"
doc.save(Path(sys.argv[1]))
