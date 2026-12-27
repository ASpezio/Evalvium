"""Read back the synthetic exported Excel file. Standard library only."""
import json
import sys
import xml.etree.ElementTree as ET
import zipfile

ns = {"m": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"}
with zipfile.ZipFile(sys.argv[1]) as archive:
    assert archive.testzip() is None
    def xml(p):
        return ET.fromstring(archive.read("xl/" + p + ".xml"))
    names = [e.get("name") for e in xml("workbook").findall("m:sheets/m:sheet", ns)]
    styles = xml("styles")
    xfs = styles.find("m:cellXfs", ns)
    fills = styles.find("m:fills", ns)
    assert len(xfs) == int(xfs.get("count")) and len(fills) == int(fills.get("count"))
    def parse(sheet):
        assert sheet.find(".//m:f", ns) is None
        rows = []
        for r in sheet.findall(".//m:sheetData/m:row", ns):
            cells = []
            for c in r.findall("m:c", ns):
                value = c.find("m:v", ns)
                color = fills[int(xfs[int(c.get("s"))].get("fillId"))].find("m:patternFill/m:fgColor", ns)
                cells.append((None if value is None else float(value.text),
                              "".join(e.text or "" for e in c.findall(".//m:t", ns)),
                              color.get("rgb", "")[-6:] if color is not None else ""))
            rows.append(cells)
        return rows
    matrix = parse(xml("worksheets/sheet1"))
    detail = parse(xml("worksheets/sheet2"))
    headers = [c[1] for c in matrix[1]]
    assert len(headers) == 5 and "SCOPE LEAK" not in repr(matrix)
    assert all(("Outside" not in text and "Out-of-scope" not in text) for text in headers)
    assert sum("Расчёт" in h for h in headers) == 3 and sum("Units" in h for h in headers) == 1
    assert {row[0][1] for row in matrix[2:]} == {"001", "Пример Два", "Без данных"}
    assert all(row[0][0] is None for row in matrix[2:]), "numeric identifiers converted to a number"
    cells = [c for row in matrix[2:] for c in row[1:]]
    expected = [(0.0, "FFC7CE"), (75.0, "FFEB9C"), (100.0,"C6EFCE"), (80.0,"C6EFCE"), (50.0,"FFEB9C")]
    assert sorted((c[0],c[2]) for c in cells if c[0] is not None) == sorted(expected), cells
    gray = [c for c in cells if c[0] is None]
    assert all(c[1:] == ("—", "D8DCE6") for c in gray), gray
    evidence = [r for r in detail[2:] if r[0][1] == "001" and r[3][1] == "Расчёт" and r[4][0] is not None]
    assert sorted((r[4][0],r[5][0],r[6][0]) for r in evidence) == [(0,4,0),(8,10,80)]
    print(json.dumps({"sheets": names, "gray": len(gray)}))
