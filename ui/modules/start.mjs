// Точка сборки зависимостей без бандлера. Классические скрипты до неё только
// регистрируют оболочку. Браузер связывает граф импортов до первого refresh.
import { mdToHtml } from "./passive-markdown.mjs";
import * as interfaceLevel from "./interface-level.mjs";
import { showFirstRun } from "./first-run.mjs";
/* @edition checking */
import { submissions } from "./checking/submissions-screen.mjs";
import { model } from "./checking/model-screen.mjs";
import { gradeLimits } from "./checking/check-rules.mjs";
import { report } from "./checking/report-screen.mjs";
import { createAssignmentScreen } from "./checking/assignment-screen.mjs";
import { createMcpLog } from "./checking/mcp-log.mjs";
import { createDocumentWorkspace } from "./checking/document-workspace.mjs";
/* @end */
/* @edition journal */
import { createGradebookScreen } from "./journal/gradebook-screen.mjs";
import { createCalendar } from "./journal/calendar.mjs";
import * as journalCharts from "./journal/charts.mjs";
/* @end */

startApp({
  interfaceLevel,
  showFirstRun,
  mdToHtml,
  /* @edition checking */
  checkingViews: { submissions, model, gradeLimits, report },
  createAssignmentScreen,
  createMcpLog,
  createDocumentWorkspace,
  /* @end */
  /* @edition journal */
  createGradebookScreen,
  createCalendar,
  journalCharts,
  /* @end */
});
