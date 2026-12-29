function bench(n)
  local m = {}
  for i = 0, n - 1 do
    m[i] = i * 3
  end
  local s = 0
  for i = 0, n - 1 do
    s = s + (m[i] or 0)
  end
  return s
end
