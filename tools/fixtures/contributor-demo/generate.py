"""Generate two deterministic, synthetic submissions; no Office or network needed."""
import argparse
import json
from pathlib import Path
from xml.sax.saxutils import escape
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
S = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PR = "http://schemas.openxmlformats.org/package/2006/relationships"
CT = "http://schemas.openxmlformats.org/package/2006/content-types"


def write_package(path, parts):
    path.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(path, "x") as archive:
        for name, value in sorted(parts.items()):
            info = ZipInfo(name, (2020, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, value.encode("utf-8"), compress_type=ZIP_DEFLATED)


def content_types(items):
    return (f'<Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            + "".join(f'<Override PartName="/{part}" ContentType="application/vnd.openxmlformats-officedocument.{kind}+xml"/>' for part, kind in items)
            + '</Types>')


def rel(kind, dest):
    return f'<Relationships xmlns="{PR}"><Relationship Id="rId1" Type="{R}/{kind}" Target="{dest}"/></Relationships>'


def write_task(path):
    part = "word/document.xml"
    lines = ["ПР1. Учебная закупка", "Укажите количество 3 и цену 4. Рассчитайте стоимость формулой умножения.",
             "Проверьте, что при замене количества с 3 на 5 результат меняется с 12 на 20."]
    text = ''.join(f'<w:p><w:r><w:t>{escape(line)}</w:t></w:r></w:p>' for line in lines)
    write_package(path, {"[Content_Types].xml": content_types([(part, "wordprocessingml.document.main")]),
                         "_rels/.rels": rel("officeDocument", part),
                         part: f'<w:document xmlns:w="{W}"><w:body>{text}<w:sectPr/></w:body></w:document>'})


def write_sheet(path, formula):
    header = ''.join(f'<c r="{c}1" t="inlineStr"><is><t>{v}</t></is></c>'
                     for c, v in zip("ABC", ("Количество", "Цена", "Стоимость")))
    result = "<f>A2*B2</f><v>12</v>" if formula else "<v>12</v>"
    wb, sheet = 'xl/workbook.xml', 'xl/worksheets/sheet1.xml'
    write_package(path, {"[Content_Types].xml": content_types([(wb, 'spreadsheetml.sheet.main'), (sheet, 'spreadsheetml.worksheet')]),
                         "_rels/.rels": rel("officeDocument", wb),
                         wb: f'<workbook xmlns="{S}" xmlns:r="{R}"><sheets><sheet name="Расчёт" sheetId="1" r:id="rId1"/></sheets></workbook>',
                         "xl/_rels/workbook.xml.rels": rel("worksheet", "worksheets/sheet1.xml"),
                         sheet: f'<worksheet xmlns="{S}"><sheetData><row r="1">{header}</row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>4</v></c><c r="C2">{result}</c></row></sheetData></worksheet>'})


def generate(dest):
    if dest.exists() and (not dest.is_dir() or any(dest.iterdir())):
        raise ValueError(f"Destination is not empty: {dest}")
    dest.mkdir(parents=True, exist_ok=True)
    write_task(dest / "assignment" / "ПР1.docx")
    for ident, formula in (("01", True), ("02", False)):
        write_sheet(dest / "submissions" / "Демо-группа" / f"Студент {ident}" / "ПР1.xlsx", formula)
    expected = {"sheet": "Расчёт", "cell": "C2", "cached_total": 12,
                "01": {"formula": "A2*B2", "after_A2_becomes_5": 20},
                "02": {"formula": None, "after_A2_becomes_5": 12}}
    (dest / "expected.json").write_bytes((json.dumps(expected, indent=2, ensure_ascii=False) + "\n").encode())
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="a new or empty output directory")
    args = parser.parse_args()
    try:
        print(generate(args.destination))
    except ValueError as exc:
        parser.exit(2, f"{exc}\n")
