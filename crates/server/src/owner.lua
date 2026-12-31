local id=KEYS[1]
if redis.call('hget',id,'owner')~=ARGV[1] then return 0 end
if ARGV[2]=='delete' or (ARGV[2]=='params' and tonumber(ARGV[3])<=tonumber(redis.call('hget',id,'dl') or 0)) then
 local prefix=redis.call('hget',id,'prefix')
 redis.call('del',id,'send:pending:'..id)
 redis.call('zadd',KEYS[2],0,prefix and (prefix..'-'..id) or id)
elseif ARGV[2]=='params' then redis.call('hset',id,'dlimit',ARGV[3])
else redis.call('hset',id,'auth',ARGV[3],'pwd','true','nonce',ARGV[4]) end
return 1
