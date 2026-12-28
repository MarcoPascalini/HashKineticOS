"""Source-level candidates only. Run from repository root with Python 3."""
import csv,re,json,collections,bisect,argparse
parser=argparse.ArgumentParser()
parser.add_argument('--review-only',action='store_true',help='Scan local Rust sources without requiring a ReactOS checkout')
review_only=parser.parse_args().review_only
from pathlib import Path
out=Path('build/local-review' if review_only else 'build/reactos-audit')
out.mkdir(parents=True,exist_ok=True)
root=Path('upstream/reactos')
if not review_only and not (root/'ntoskrnl').is_dir():parser.error('Missing upstream/reactos/ntoskrnl')
index=collections.defaultdict(set)
totals=collections.Counter()
def table(name,header):
 f=(out/name).open('w',encoding='utf-8',newline='')
 w=csv.writer(f);w.writerow(header.split());return f,w
def key(n):return n.lower().replace('_','')
# Per-symbol review complements the line scan. Grouped and multiline arms
# must retain every API name. Nested matches are candidates, never proof.
def windows_review():
 records=[]
 occurrences=collections.Counter()
 arm=re.compile(r'(?m)^([ \t]*)((?:"\w+"\s*\|\s*)*"\w+")\s*=>\s*')
 for file in ('windows.rs','win_user.rs','win_crt.rs','windows32.rs'):
  path=Path('kernel/src')/file
  text=path.read_text(encoding='utf-8')
  boundaries=list(re.finditer(r'(?m)^\s*// (?:exports:(\w+)|end exports)',text))
  for pos,b in enumerate(boundaries):
   if not b[1]:continue
   end=boundaries[pos+1].start() if pos+1<len(boundaries) else len(text)
   for match in arm.finditer(text,b.end(),end):
    if len(match[1])!=8:continue
    rhs=text[match.end():match.end()+200]
    constant=re.match(r'(?:\{\s*)?(?:return\s+)?(?:Ok\((0|1|true|false|STATUS_SUCCESS(?: as u64)?|STATUS_NOT_IMPLEMENTED(?: as u64)?|0x8000_4001(?:u64)?)\)|ok_clear\(p,\s*([01])\))',rhs)
    line=text.count('\n',0,match.start())+1
    for name in re.findall(r'"(\w+)"',match[2]):
     key=(b[1],name)
     occurrences[key]+=1
     records.append((key,path.as_posix(),line,constant and (constant[1] or constant[2])))
 with (out/'windows-arms.csv').open('w',encoding='utf-8',newline='') as stream:
  writer=csv.writer(stream)
  writer.writerow(['group','api','path','line','occurrences','constant_candidate'])
  for key,path,line,value in sorted(records):
   writer.writerow([*key,path,line,occurrences[key],value])
windows_review()
f,w=table('review.csv','path line reason excerpt')
for base in ('kernel','user','bios'):
 for p in sorted(Path(base+'/src').rglob('*.rs')):
  for i,line in enumerate(p.read_text(encoding='utf-8',errors='replace').splitlines(),1):
   loc=f'{p.as_posix()}:{i}'
   for n in re.findall(r'\bfn\s+(\w+)',line):index[key(n)].add(loc)
   for arm in re.findall(r'((?:"\w+"\s*\|\s*)*"\w+")\s*=>',line):
    for n in re.findall(r'"(\w+)"',arm):index[key(n)].add(loc)
   for label,pat in [('placeholder',r'(?i)\b(stub\w*|todo|fixme|placeholder|unimplemented|fake|no.op|pretend|simulated)\b'),('constant return',r'=>\s*\{?\s*(?:return )?(?:Ok\((?:0|1|true|STATUS_SUCCESS[^)]*)\)|ok_clear\(p, [01]\)|[01],)'),('success to inspect',r'\b(?:STATUS_SUCCESS|return Ok\(0\)|ok_clear\(p, 1\))')]:
    m=re.search(pat,line)
    if m:
     w.writerow([p,i,label,line[max(0,m.start()-65):m.end()+70].strip()]);totals[label]+=1;break
f.close()
if review_only:
 (out/'counts.json').write_text(json.dumps(totals,indent=2))
 print(totals)
 raise SystemExit(0)
# Preserve source lines while removing comments, strings and directive continuations.
strip=re.compile(r'(?m)^[ \t]*#(?:[^\n]*\\\n)*[^\n]*|//[^\n]*|/\*[\s\S]*?\*/|"(?:\\.|[^"\\])*"|\x27(?:\\.|[^\x27\\])*\x27')
decl=re.compile(r'\b([A-Za-z_]\w*)\s*\((?:[^(){};]|\([^(){};]*\))*\)\s*(?:const\s*)?\{')
f,w=table('inventory.csv','source line function status HKOS_candidates')
names=set()
for p in sorted(root.rglob('*')):
 if p.suffix.lower() not in {'.c','.cpp','.cc','.cxx','.h','.hpp','.inl','.s','.asm','.spec'}:continue
 totals['files']+=1
 s=p.read_bytes().decode('latin1')
 lines=[m.start() for m in re.finditer('\n',s)]
 if p.suffix.lower()=='.spec':matches=re.finditer(r'(?m)^\s*(?:@|\d+)\s+\w+\s+(?:-\S+\s+)*(\w+)\s*\(',s)
 elif p.suffix.lower() in {'.s','.asm'}:matches=re.finditer(r'(?im)^[ \t]*(?:PUBLIC|GLOBAL|LEAF_ENTRY|NESTED_ENTRY|PROC)[ (\t]+(\w+)',s)
 else:matches=decl.finditer(strip.sub(lambda m:' '*len(m[0]),s))
 for m in matches:
  n=m[1]
  if n in {'if','for','while','switch','catch','return','sizeof','__except','__attribute__','__declspec'}:continue
  hits=index.get(key(n),())
  status='review match' if hits else 'no name match'
  totals[status]+=1;names.add(n)
  w.writerow([p.relative_to(root).as_posix(),bisect.bisect_left(lines,m.start(1))+1,n,status,';'.join(sorted(hits)[:12])])
f.close()
totals['distinct names']=len(names)
(out/'counts.json').write_text(json.dumps(totals,indent=2))
print(totals)
