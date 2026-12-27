"""Static deployment contracts; never installs an application or edits a real policy."""
from pathlib import Path
from xml.etree import ElementTree as ET
import json, unittest, re

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[1]
class Deployment(unittest.TestCase):
    def test_silent_preserves_profiles(self):
        nsi=(ROOT/'tools/setup.nsi').read_text(encoding='utf-8-sig')
        self.assertNotIn('taskkill',nsi.lower())
        self.assertNotIn('icacls',nsi.lower())
        for name,label in (('UnSecBackup','un_backup_skip'),('UnSecData','un_data_skip')):
            section=re.search(r'Section /o [^\n]* '+name+r'\n(.*?)SectionEnd',nsi,re.S)
            self.assertIsNotNone(section)
            self.assertIn('IfSilent '+label,section[1])
            self.assertIn(label+':',section[1])
        self.assertIn('SetErrorLevel 1618',nsi)
        self.assertIn('proverka-portable.json',nsi)
    def test_msi_has_no_custom_actions_or_profile_deletion(self):
        wix=ET.parse(HERE/'package.wxs').getroot();ns={'w':'http://wixtoolset.org/schemas/v4/wxs'}
        self.assertEqual(wix.find('w:Package',ns).attrib['Scope'],'perMachine')
        self.assertIsNone(wix.find('.//w:CustomAction',ns))
        self.assertIsNone(wix.find('.//w:RemoveFile',ns))
        names={e.attrib['Name'] for e in wix.findall('.//w:File',ns)}
        self.assertEqual(names,{'$(var.Exe)','ИНСТРУКЦИЯ.md','Evalvium.ico','msi-managed.txt'})
        self.assertIn('NSIS_MACHINE',(HERE/'package.wxs').read_text())
    def test_policy_templates_and_locale_strings(self):
        admx=ET.parse(HERE/'policy/Evalvium.admx').getroot()
        policy=admx.find('.//policy')
        self.assertEqual(policy.attrib['class'],'Machine')
        self.assertEqual(policy.attrib['key'],r'SOFTWARE\Policies\Spezio\Evalvium')
        self.assertEqual(policy.find('./elements/text').attrib['valueName'],'Policy')
        for lang in ('ru-RU','en-US'):
            tree=ET.parse(HERE/f'policy/{lang}/Evalvium.adml')
            ids={e.attrib['id'] for e in tree.findall('.//string')}
            self.assertEqual(ids,{'Desktop','Evalvium','PolicyName','PolicyExplain'})
            self.assertEqual(tree.find('.//textBox').attrib['refId'],'PolicyValue')
        sample=json.loads((ROOT/'docs/enterprise/policy.example.json').read_text())
        self.assertEqual(sample['schema'],1)
    def test_three_editions(self):
        s=(HERE/'build-windows.ps1').read_text(encoding='utf-8-sig')
        self.assertIn("@('full','checking','journal')",s)
        self.assertIn('Test-EditionAssets',s)
        self.assertIn('evalvium-portable.json',s)
        self.assertNotIn('Start-Process',s)
if __name__=='__main__':unittest.main()
