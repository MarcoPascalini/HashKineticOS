"""Audit the HKUX checkpoint without trusting imported completion flags."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / 'docs/hkos-ui'


def load(kind):
    path = DOC / f'HKOS2-Desktop-Explorer-Adaptive-UI-{kind}.json'
    return json.loads(path.read_text(encoding='utf8'))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def ready(plan, state, root=ROOT):
    tickets = {t['id']: t for t in plan['tickets']}
    order = plan['topological_order']
    status = state['tickets']
    require(len(tickets) == len(order) == len(plan['tickets']) == 124, 'Invalid ticket count')
    require(set(order) == set(status) == set(tickets), 'Plan and status differ')
    subs = [s['id'] for t in tickets.values() for s in t['subtickets']]
    require(len(set(subs)) == len(subs) == 303, 'Invalid subtickets')
    allowed = set('planned audited in_progress implemented_unverified verified verified_existing partial blocked failed experimental not_applicable'.split())
    seen, verified, queue = set(), set(), []
    links = state['added_enabling_tickets']
    require(len({x['id'] for x in links}) == len(links), 'Duplicate enabling ticket')
    for item in links:
        require(item['parent'] in tickets and item['id'] not in tickets, item['id'])
        require(item['status'] in allowed, item['id'])
        if item['status'] in ('verified', 'verified_existing'):
            require(item.get('tests') and all((root / p).is_file() for p in item['tests']), item['id'])
        else:
            require(item.get('next_action'), item['id'])
    for key in order:
        t, row = tickets[key], status[key]
        deps = set(t['dependencies'])
        require(deps <= seen, 'Invalid order or cycle at ' + key)
        seen.add(key)
        expected = {s['id'] for s in t['subtickets']}
        done = set(row['completed_subtickets'])
        require(done <= expected and row['status'] in allowed, key)
        pending = [x['id'] for x in links if x['parent'] == key and
                   x['status'] not in ('verified', 'verified_existing')]
        if row['status'] in ('verified', 'verified_existing'):
            require(done == expected and not pending and not row['blockers'], key)
            require(deps <= verified and row['tests'] and row['actual_source_paths'], key)
            for path in row['tests'] + row['screenshots'] + row['actual_source_paths']:
                require((root / path).is_file(), path)
            verified.add(key)
        elif row['status'] in ('blocked', 'failed'):
            require(row['blockers'] and row.get('next_action'), key)
        elif row['status'] == 'not_applicable':
            require(row.get('justification'), key)
        elif deps <= verified:
            queue.extend(pending or [key])
    return queue


if __name__ == '__main__':
    state = load('Status')
    queue = ready(load('Backlog'), state)
    require(queue == state['next_ready_tickets'], 'Stale checkpoint. Recompute ' + str(queue))
    print(json.dumps({'next_ready_tickets': queue}, indent=2))
