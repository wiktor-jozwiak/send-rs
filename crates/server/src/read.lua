-- Rotate the challenge and reserve a download atomically. Leases expire
-- independently of the link if a server dies before the stream completes.
local id, leases = KEYS[1], KEYS[2]
if redis.call('exists', id)==0 then return {0,0,0} end
if redis.call('hget',id,'nonce')~=ARGV[1] or redis.call('hget',id,'auth')~=ARGV[2] then return {-1,0,0} end
local now=tonumber(redis.call('time')[1])
redis.call('zremrangebyscore',leases,'-inf',now)
local left=tonumber(redis.call('hget',id,'dlimit') or 1)-tonumber(redis.call('hget',id,'dl') or 0)-redis.call('zcard',leases)
if left<=0 then return {0,0,0} end
local ttl=redis.call('pttl',id)
redis.call('hset',id,'nonce',ARGV[3])
if ARGV[4]=='1' then
 redis.call('zadd',leases,now+600,ARGV[3])
 redis.call('pexpire',leases,math.min(600000,ttl))
end
return {1,left,ttl}
