-- An absent revision is the pre-migration representation. Conditional
-- writes must see exactly the generation returned together with the bytes.
local old = redis.call('GET', KEYS[1])
local revision = redis.call('GET', KEYS[2]) or '"legacy"'
if ARGV[1] == 'read' then return {old,revision} end
if ARGV[1] == 'create' and old then return 0 end
if ARGV[1] == 'replace' and (not old or revision ~= ARGV[2]) then return 0 end
redis.call('SET', KEYS[1], ARGV[3], 'EX', ARGV[5])
redis.call('SET', KEYS[2], ARGV[4], 'EX', ARGV[5])
return 1
