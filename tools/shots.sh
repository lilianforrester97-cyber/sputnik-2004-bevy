#!/bin/bash
# Кадры для проверки глазами, программной видеокартой. Список в tools/shots.txt: имя и ключи запуска.
set -u
mkdir -p shots
Xvfb :77 -screen 0 1920x1080x24 -nolisten tcp > /dev/null 2>&1 &
sleep 2
export DISPLAY=:77 WGPU_BACKEND=vulkan VK_ICD_FILENAMES="$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -n 1)"
fail=0
# замер F8 целиком: числа программной видеокарты ничего не значат, важно, что он доходит до конца
start=$(date +%s)
timeout 400 target/play/sputnik --size 320x180 --radius 200 --novsync --play --probe --quit > shots/zamer.log 2>&1 < /dev/null
echo "== замер: код $?, $(( $(date +%s) - start )) с, ошибок $(grep -c ERROR shots/zamer.log)"
grep -aE 'ERROR|panicked|замер' shots/zamer.log | cut -c1-300 | tail -n 14
cp target/play/zamer.txt shots/ || fail=1
[ -n "${ONLY:-}" ] && exit $fail
while read -r name args; do
  [ -z "$name" ] && continue
  start=$(date +%s)
  # shellcheck disable=SC2086
  timeout 420 /usr/bin/time -f 'память %M КБ' target/play/sputnik --size 960x540 --shot "shots/$name.png" $args > "shots/$name.log" 2>&1 < /dev/null
  code=$?
  echo "== $name: код $code, $(( $(date +%s) - start )) с, ошибок $(grep -c ERROR "shots/$name.log")"
  grep -aE 'ERROR|panicked|мир загружен|предметов в радиусе|память|видеопамять' "shots/$name.log" | cut -c1-500 | sort -u | head -n 12
  [ -s "shots/$name.png" ] || fail=1
done < tools/shots.txt
exit $fail
