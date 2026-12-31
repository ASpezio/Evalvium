# Evalvium: getting started

Version 3.0.0 is a Windows 10/11 x64 desktop application and requires WebView2.

In **Settings → Appearance**, Precision can follow the Windows setting or stay light or dark. Numbered steps mark the current section, and the docked or separate AI chat follows the same theme. Existing Orbit and Terminal profiles move to Precision without resetting fonts or palettes.

1. Choose **Русский** or **English** on the first screen. Change the language later in Settings without reinstalling.
2. Select your workspace and storage. SQLite suits frequent edits and large gradebooks; JSON is easy to inspect and move. Never move individual database files from a running application. Use the built-in backup for transfers.
3. **Grading:** select student files or a folder, the assignment and its criteria. Connect only a model server you trust. Check the suggested grade against the original work before adding it to the gradebook.
4. **Gradebook:** create a class and subject, then choose a semester. Back up the profile before a bulk import or edit. Standalone editions include only their respective workspace.
5. AI chat can stay in the main window or be detached from its header. Dictation requires microphone permission; selecting an interface language does not send files to a translation service.

**Check the original layout.** The built-in DOC view recognises table cells but cannot reproduce Word pagination. For a legacy DOC, XLS or PPT, open and save it in the corresponding Microsoft Office application, then select **Office window** to see the visible portion of one window, not the entire document. For supported modern Word/Excel formats use a PDF from the open document; for PowerPoint use a native slide or import an exported PNG. [More about previews and updates (RU)](../NATIVE-REFERENCE-AND-UPDATES.md).

In the **Approximate preview** notice, choose **Open in Word**, **Open in Excel** or **Open in PowerPoint**. When you confirm, the installed application opens the original in Protected View. Without Office you can continue in the built-in viewer; no files or grades are changed.

### Offline dictation
In the AI chat open **Dictation → On this computer · TinyASR → Download model (33.7 MiB)**. The app downloads and verifies a language pack and a voice activity detector from GitHub without switching on the microphone. Choose your spoken language and input device and click **Save**. Internet access is no longer needed for recognition.

Click **Microphone**, speak, and click again to stop. Audio stays in memory on this computer; your CPU transcribes it. Review or edit the draft and click **Send** separately. Esc cancels recording or discards pending results. Each recording lasts at most two minutes. Chat is not present in the gradebook-only edition. An interrupted or damaged download can be retried without replacing the existing pack; local recognition never switches automatically to a remote API, Web Speech or Windows voice typing. Sources and licenses are accessible in Dictation.
