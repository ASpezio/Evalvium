# Пакетный импорт / Bulk submission import

**Работы студентов → Архивы LMS и исходники… / Student submissions → LMS and source archives…**

1. Выберите группу со списком студентов, семестр и задание или «Без задания». Выберите ZIP или папку. Для анонимного режима сначала вернитесь к обычному просмотру: в разборе видны имена.
2. Проверьте ФИО, пропущенные файлы и связи вложений. При совпадении фамилий одной фамилии недостаточно. Поле можно исправить вручную или пропустить строку. Выделение слева используется для группировки, разделения и исключения, а не для запуска проверки.
3. Подтвердите импорт. Оригинальный ZIP не меняется. Ранее добавленные файлы в той же области не дублируются; изменившийся после просмотра источник требует нового разбора. Изменённые файлы в новом разборе не заменяют предыдущую сдачу.
4. «Проверить эту партию» открывает штатный сценарий проверки только для добавленных работ. Сам импорт не обращается к модели, не выставляет оценки и не отправляет их в LMS.

| Источник | Что выбрать и как трактовать результат |
|---|---|
| Moodle | ZIP «Скачать все ответы» или распакованная папка. Распознаются стандартные префиксы файлов и папок ответа. Прямой обмен через Moodle Web Service и обычный импорт Moodle из приложения сохраняются отдельно. |
| Canvas | ZIP **Download Submissions** одного задания. Выгрузка обычно содержит последнюю попытку студента. Учитываются имена и префиксы; числовые поля не отождествляются с ID местного студента или номером попытки. Разные пары идентификаторов остаются отдельными. Анонимные и групповые ответы перепроверьте вручную. |
| Google Classroom | Скачайте именно папку задания из Google Диска класса. Единого обязательного формата имени нет; проверяйте папки студентов и/или имена файлов. При совпадении авторов оставьте строку неподтверждённой до ручного выбора. |
| Обычная папка / ZIP | Сопоставление названий папок и файлов со списком группы. Только ясно названные вложения предлагаются как комплект; однотипные и обозначенные повторные попытки можно группировать вручную. |
| Исходники одной работы | Папки `src/`, `tests/` и другие разделы одного проекта группируются в одну сдачу независимо от имён. Автор задаётся вручную. Разрешённые исходники читаются как учебные материалы; сборка, запуск программ, установка зависимостей, запуск ядра Notebook и TeX не выполняются. |

Лимиты одной партии: 1500 записей, 256 МиБ в сумме, 64 МиБ на файл. Для папок глубина не более 16. Неподдерживаемые файлы, служебные папки и ссылки не импортируются. Для надёжного сопоставления не смешивайте разные задания или группы в одной выгрузке. В выгрузке папки время копирования не является подтверждением времени отправки в LMS; для официального срока открывайте запись в LMS. Не каждый Canvas/Drive файл можно привязать автоматически. Никакого входа в Google/Canvas, OAuth, фоновой синхронизации, возврата обратной связи или загрузки по ссылкам эта функция не добавляет.

### English

Choose one downloaded assignment ZIP or folder, then a group, semester and assignment (or no assignment). Review matched names, excluded files and bundles. Ambiguous names, anonymous work and unfamiliar filenames need manual assignment or exclusion. For Canvas, use **Download Submissions**; a normal export includes the most recent submission rather than every prior attempt. For Classroom, download the assignment folder from the class Google Drive. Moodle's existing direct web service is a separate option; this local importer never signs in to an LMS. To keep the nested sources of one project together, explicitly choose **Source archive for one submission**, then assign the student. The preview does not save work, execute code or start grading. After confirming, **Grade this batch** enters the normal grading workflow for the newly added submissions only.

[Canvas instructor guide: download assignment submissions](https://community.instructure.com/en/en/kb/articles/660693-how-do-i-download-all-student-submissions-for-an-assignment) · [Google Classroom: class Drive folder](https://support.google.com/edu/classroom/answer/9750178) · [Moodle assignment](https://docs.moodle.org/405/en/mod/assign/view)
