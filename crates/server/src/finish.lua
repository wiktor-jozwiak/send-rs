local id, leases, queue = KEYS[1], KEYS[2], KEYS[3]
if redis.call('exists',id)==0 then return 0 end
if ARGV[2]=='renew' then
 if not redis.call('zscore',leases,ARGV[1]) then return 0 end
 redis.call('zadd',leases,tonumber(redis.call('time')[1])+600,ARGV[1])
 redis.call('pexpire',leases,math.min(600000,redis.call('pttl',id)))
 return 1
end
if redis.call('zrem',leases,ARGV[1])==0 then return 0 end
local dl=redis.call('hincrby',id,'dl',1)
if dl>=tonumber(redis.call('hget',id,'dlimit') or 1) then
 local prefix=redis.call('hget',id,'prefix')
 redis.call('del',id,leases)
 redis.call('zadd',queue,0,prefix and (prefix..'-'..id) or id)
end
return 1
