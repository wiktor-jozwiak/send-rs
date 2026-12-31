-- Compare and rotate the challenge and consume a download in one operation.
local id=KEYS[1]
if redis.call('exists',id)==0 then return {0,0,0} end
if redis.call('hget',id,'nonce')~=ARGV[1] or redis.call('hget',id,'auth')~=ARGV[2] then return {-1,0,0} end
local left=tonumber(redis.call('hget',id,'dlimit') or 1)-tonumber(redis.call('hget',id,'dl') or 0)
if left<=0 then return {0,0,0} end
local ttl=redis.call('pttl',id)
redis.call('hset',id,'nonce',ARGV[3])
if ARGV[4]=='1' then
 if left==1 then
  redis.call('del',id)
  redis.call('zadd',KEYS[2],0,id)
 else redis.call('hincrby',id,'dl',1) end
end
return {1,left,ttl}
