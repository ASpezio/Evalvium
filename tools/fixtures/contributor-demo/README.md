# Одинаковое число, разные решения / Same total, different work

[Готовые файлы / Ready-to-use sample](sample/) · [Ожидаемые значения / Expected values](sample/expected.json)

**RU.** В папке assignment один DOCX с заданием: умножить количество 3 на цену 4. В submissions лежат две работы с одинаковыми именами файлов и разными папками студентов. На листе «Расчёт» оба результата C2 показывают 12; у Студента 01 это формула A2*B2, у Студента 02 число введено вручную. Если заменить A2 на 5, правильная модель таблицы пересчитывается в 20, а литерал остаётся 12. Это ожидаемые факты файла, не автоматический вердикт о студенте.

**EN.** The assignment asks for quantity × unit price. Both sheets initially show 12 in C2. Student 01 uses a formula; Student 02 types the result. Changing A2 from 3 to 5 would yield 20 and 12 respectively. Separate student folders intentionally contain the same filename. These are input facts, not model scores.

All names, groups and content are synthetic. No macros, accounts, external relationships, student identifiers or model calls. The fixtures can be used without creating a real profile. To regenerate, give the script a new or empty directory. The test re-generates an independent copy and compares both contents and workbook structures:

```sh
python3 tools/fixtures/contributor-demo/generate.py /tmp/new-proverka-sample
python3 tools/fixtures/contributor-demo/test_fixture.py
```

On Windows use `py -3` and your own empty destination, e.g. `$env:TEMP\new-proverka-sample`.
