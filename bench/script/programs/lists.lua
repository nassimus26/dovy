function bench(n)
  local xs = {}
  for i = 0, n - 1 do
    xs[#xs + 1] = i * i % 1000
  end
  local s = 0
  for _, x in ipairs(xs) do
    s = s + x
  end
  return s
end
