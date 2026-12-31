"""Acknowledge phase boundaries over stdio. Only monitor the two named cgroups and the test browser."""
from pathlib import Path
import time,os,json,select,sys,psutil
out=Path(os.environ['OUT'])
groups=[]
for line in (out/'pids').read_text().splitlines():
    pid=line.split()[1]
    groups.append(Path('/sys/fs/cgroup'+Path('/proc/'+pid+'/cgroup').read_text().strip().split('::')[1]))
node=psutil.Process(os.getppid())
ticks={}
M=1048576
def container(g):
    stat=dict(l.split() for l in (g/'memory.stat').read_text().splitlines())
    total=int((g/'memory.current').read_text())
    return dict(cpu=int((g/'cpu.stat').read_text().split()[1])/1e6,
        mem=total/M,work=(total-int(stat['inactive_file']))/M,anon=int(stat['anon'])/M,
        cache=int(stat['file'])/M,swap=int((g/'memory.swap.current').read_text())/M)
def browser():
    total=0
    for p in node.children(recursive=True):
        if p.pid==os.getpid():continue
        try:
            t=p.cpu_times()
            ticks[p.pid]=t.user+t.system
            total+=p.memory_full_info().pss
        except (psutil.Error,FileNotFoundError):pass
    return dict(cpu=sum(ticks.values()),pss=total/M)
def sample():
    return dict(t=time.monotonic(),app=container(groups[0]),db=container(groups[1]),browser=browser(),
        available=psutil.virtual_memory().available/M)
with (out/'samples.jsonl').open('w') as f:
    while True:
        ready,_,_=select.select([sys.stdin],[],[],.15)
        tag=''
        if ready:
            tag=sys.stdin.readline().strip()
            if not tag:break
        row=sample()
        row['tag']=tag
        f.write(json.dumps(row)+'\n')
        if tag:
            f.flush()
            print('ok',flush=True)
