#!/usr/bin/env python3
"""Verify the documented baseline/PR workflow using installed helper bytes."""
import argparse
import hashlib
import json
import os
import shutil
from pathlib import Path
import subprocess
import tempfile
import zipfile


def run(args, cwd, expected=0):
    result=subprocess.run([str(a) for a in args],cwd=cwd,capture_output=True,text=True,timeout=90,
                          env={**os.environ, 'TS_CRAP_FAIL_ON_VIOLATION': '1'})
    if result.returncode!=expected:
        raise RuntimeError(f'{args}: expected {expected}, got {result.returncode}\n{result.stdout}\n{result.stderr}')
    return result.stdout


def verify(archive, scanner, vitest=None, output=None, jest=None):
    if vitest and jest:
        raise ValueError('Choose --vitest or --jest, not both')
    archive,scanner=archive.resolve(),scanner.resolve()
    fields=Path(str(archive)+'.sha256').read_text().split()
    if len(fields)!=2 or fields[1].lstrip('*')!=archive.name or fields[0]!=hashlib.sha256(archive.read_bytes()).hexdigest():
        raise ValueError('Invalid helper archive checksum')
    with tempfile.TemporaryDirectory(prefix='ts-crap CI guide ü ') as temporary:
        root=Path(temporary).resolve(); project=root/'checkout';project.mkdir()
        with zipfile.ZipFile(archive) as bundle:
            names=set()
            for entry in bundle.infolist():
                parts=entry.filename.split('/')
                if (len(parts)!=2 or parts[0]!='ts-crap-coverage-helpers' or parts[1] in ('','.','..')
                    or '\\' in entry.filename or ':' in entry.filename or entry.filename in names
                    or (entry.external_attr>>16)&0o170000!=0o100000):
                    raise ValueError('Invalid helper archive member')
                names.add(entry.filename)
            bundle.extractall(root)
        helpers=root/'ts-crap-coverage-helpers'
        version=json.loads((helpers/'version.json').read_text())['scannerVersion']
        if run([scanner,'--version'],root).strip()!='ts-crap '+version: raise ValueError('Helper/scanner version mismatch')
        run(['git','init','--quiet',project],root)
        run(['git','config','user.name','CI guide verification'],project)
        run(['git','config','user.email','ci-guide@example.invalid'],project)
        # Jest runs CommonJS through babel-jest, so its guide uses a .ts source.
        source=project/'src'/('price.ts' if jest else 'price.mts');source.parent.mkdir()
        original='export function price(q: number) {\n  if (q > 0) return q * 4;\n  return 0;\n}\n'
        source.write_bytes(original.encode())
        (project/'test.mjs').write_text("import {price} from './src/price.mts'; if(price(1)!==4) throw Error('incorrect price');\n")
        if vitest:
            vitest=vitest.resolve()
            (project/'node_modules').symlink_to(vitest.parent.parent,target_is_directory=True)
            (project/'test.mjs').write_text("import {test,expect} from 'vitest'; import {price} from './src/price.mts'; test('price',()=>expect(price(1)).toBe(4));\n")
            (project/'vitest.config.mjs').write_text("import {defineConfig} from 'vitest/config'; export default defineConfig({test:{include:['test.mjs'],maxWorkers:1,coverage:{provider:'istanbul',include:['src/**/*.mts']}}});\n")
        if jest:
            jest=jest.resolve()
            # jest/bin/jest.js -> node_modules; the one-step helper finds Jest there.
            (project/'node_modules').symlink_to(jest.parent.parent.parent,target_is_directory=True)
            (project/'test.mjs').unlink()
            (project/'price.test.ts').write_text("import {price} from './src/price'; test('price',()=>expect(price(1)).toBe(4));\n")
            (project/'jest.config.cjs').write_text(
                "module.exports={testEnvironment:'node',testMatch:['<rootDir>/price.test.ts'],"
                "transform:{'^.+\\\\.ts$':['babel-jest',{babelrc:false,configFile:false,"
                "presets:['@babel/preset-typescript'],plugins:['@babel/plugin-transform-modules-commonjs']}]},"
                "collectCoverageFrom:['src/**/*.ts']};\n")
        policy={'version':1,'include':['src/**'],'threshold':2,'require_coverage':True,'fail_on_empty':False}
        (project/'ts-crap.json').write_text(json.dumps(policy))
        run(['git','add','.'],project);run(['git','commit','--quiet','-m','Base source and policy'],project)
        counter=0
        # Empty until a base exists; then the base policy, for the helper and the scanner alike.
        reviewed=[]
        def collect():
            nonlocal counter
            counter+=1; directory=root/f'run-{counter}';directory.mkdir()
            native=directory/'native.json'
            if jest:
                # The guide's one-step command: framework flags and fresh paths come from the helper.
                printed=run(['node',helpers/'coverage-run.mjs','--framework','jest','--provider','babel',
                             '--format','json','--root',project,*reviewed,'--output',native,'--','--runInBand'],root)
                if '--require-coverage' not in printed: raise ValueError('coverage-run did not print the scan command')
            elif vitest:
                run(['node',helpers/'import-coverage.mjs','--root',project,'--format','istanbul',
                     *reviewed,'--input',directory/'raw/coverage-final.json','--output',native,'--','node',vitest,
                     'run','--config','vitest.config.mjs','--coverage','--coverage.provider=istanbul',
                     '--coverage.reporter=json',f'--coverage.reportsDirectory={directory / "raw"}'],root)
            else:
                run(['node',helpers/'coverage.mjs','--root',project,*reviewed,'--output',native,'--','node','test.mjs'],root)
            return directory,native
        directory,native=collect()
        baseline=project/'crap-baseline.json'
        # Manual baseline creation still returns the absolute gate result.
        run([scanner,'--root',project,'--coverage',native,'--write-baseline',baseline],root,1)
        captured=baseline.read_bytes()
        run(['git','add','crap-baseline.json'],project);run(['git','commit','--quiet','-m','Reviewed initial baseline'],project)
        base=run(['git','rev-parse','HEAD'],project).strip()
        policy_file=root/'reviewed-policy.json'
        policy_file.write_text(run(['git','show',f'{base}:ts-crap.json'],project))
        reviewed=['--config',policy_file]
        def gate(directory,native,expected):
            common=[scanner,'--root',project,*reviewed,'--coverage',native,'--baseline',baseline,'--diff',base]
            for format in ['json','sarif']:
                run([*common,'--format',format,'--output',directory/f'crap.{format}'],root,expected)
            report=json.loads((directory/'crap.json').read_text())
            sarif=json.loads((directory/'crap.sarif').read_text())
            assert report['failed']==bool(expected)
            assert sarif['version']=='2.1.0'
            return report,sarif
        assert gate(directory,native,0)[0]['files_scanned']==0
        source.write_bytes((original+'// harmless selected change\n').encode())
        run(['git','add',source.relative_to(project).as_posix()],project);run(['git','commit','--quiet','-m','Comment-only PR'],project)
        directory,previous=collect();report,_=gate(directory,previous,0)
        assert len(report['functions'])==1
        # A PR that excludes its own sources changes neither what is collected nor what is
        # gated. The later PRs keep this policy, so they check the same thing.
        (project/'ts-crap.json').write_text(json.dumps({**policy,'excluded_directories':['node_modules','.git','src']}))
        run(['git','add','ts-crap.json'],project);run(['git','commit','--quiet','-m','Policy PR'],project)
        directory,native=collect();report,_=gate(directory,native,0)
        assert len(report['functions'])==1
        source.write_bytes(original.replace('  if (q > 0)', '  if (q > 10) return q * 3;\n  if (q > 0)').encode())
        run(['git','add',source.relative_to(project).as_posix()],project);run(['git','commit','--quiet','-m','Regression PR'],project)
        directory,native=collect();report,sarif=gate(directory,native,1)
        assert report['functions'][0]['failed']
        assert any(result['ruleId']=='TSCRAP001' for result in sarif['runs'][0]['results'])
        # Failed gates retain both artifacts. Fresh collection remains repeatable.
        repeated,again=collect();gate(repeated,again,1)
        assert native.read_bytes()==again.read_bytes()
        destination=directory/'crap.json';before=destination.read_bytes()
        run([scanner,'--root',project,*reviewed,'--diff',base,'--coverage',previous,'--output',destination],root,2)
        assert destination.read_bytes()==before
        assert baseline.read_bytes()==captured
        if output:
            output.mkdir(parents=True,exist_ok=True)
            for name in ['crap.json','crap.sarif']:
                shutil.copyfile(directory/name,output/name)
    mode='Jest one-step' if jest else 'Vitest' if vitest else 'direct Node'
    print(f'PASS installed CI guide ({mode}): reviewed baseline, empty/comment/policy/regression PRs, fresh repeats, JSON/SARIF on failure, stale evidence rejection')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--archive',required=True,type=Path)
    parser.add_argument('--scanner',required=True,type=Path)
    parser.add_argument('--vitest',type=Path)
    parser.add_argument('--jest',type=Path,help='node_modules/jest/bin/jest.js with babel-jest installed beside it')
    parser.add_argument('--output',type=Path)
    args=parser.parse_args();verify(args.archive,args.scanner,args.vitest,args.output,args.jest)
