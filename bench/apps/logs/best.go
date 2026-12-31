// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Go at its best: the text made in a slice of bytes, the lines and
// fields cut without lists of them, and the key made in one buffer.

package main

import (
	"fmt"
	"os"
	"slices"
	"strconv"
	"strings"
)

type Route struct {
	name                        string
	count, errors, total, worst int64
}

func two(text []byte, n int64) []byte {
	return append(text, byte('0'+n/10), byte('0'+n%10))
}

func log(size int64) string {
	methods := []string{"GET", "GET", "GET", "POST", "PUT", "DELETE"}
	paths := []string{"/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"}
	var text []byte
	var x int64 = 1
	for i := int64(0); i < size; i++ {
		x = x * 48271 % 2147483647
		second := i * 86400 / size
		path := paths[x/120%6]
		roll := x / 7 % 100
		status := 503
		if roll < 90 {
			status = 200
		} else if roll < 94 {
			status = 404
		} else if roll < 97 {
			status = 500
		}
		micros := 100 + x/3%5000
		if status >= 500 {
			micros += 20000
		}
		text = append(text, "2026-12-11T"...)
		text = append(two(text, second/3600), ':')
		text = append(two(text, second/60%60), ':')
		text = append(two(text, second%60), "Z host-"...)
		text = append(strconv.AppendInt(text, x%20, 10), ' ')
		text = append(text, methods[x/20%6]...)
		text = append(text, ' ')
		text = append(text, path...)
		if strings.HasPrefix(path, "/api/") {
			text = strconv.AppendInt(append(text, '/'), x/720%100000, 10)
		}
		text = strconv.AppendInt(append(text, ' '), int64(status), 10)
		text = append(strconv.AppendInt(append(text, ' '), micros, 10), '\n')
	}
	return string(text)
}

func main() {
	var size int64 = 1000
	if len(os.Args) > 1 {
		size, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	text := log(size)
	routes := map[string]*Route{}
	hosts := map[string]int64{}
	hours := make([]int64, 24)
	var latencies []int64
	var key []byte
	var errors int64
	for line := range strings.SplitSeq(text, "\n") {
		if line == "" {
			continue
		}
		var fields [6]string
		for i := 0; i < 5; i++ {
			fields[i], line, _ = strings.Cut(line, " ")
		}
		fields[5] = line
		path := fields[3]
		key = append(append(key[:0], fields[2]...), ' ')
		if strings.Count(path, "/") == 3 {
			key = append(append(key, path[:strings.LastIndexByte(path, '/')]...), "/:id"...)
		} else {
			key = append(key, path...)
		}
		status, _ := strconv.Atoi(fields[4])
		micros, _ := strconv.ParseInt(fields[5], 10, 64)
		route := routes[string(key)]
		if route == nil {
			route = &Route{name: string(key)}
			routes[route.name] = route
		}
		route.count++
		route.total += micros
		if micros > route.worst {
			route.worst = micros
		}
		if status >= 500 {
			route.errors++
			errors++
			hosts[fields[1]]++
		}
		hour, _ := strconv.Atoi(fields[0][11:13])
		hours[hour]++
		latencies = append(latencies, micros)
	}
	slices.Sort(latencies)
	n := len(latencies)
	fmt.Println(n, len(routes), errors, latencies[n/2], latencies[n*99/100])
	busiest := make([]*Route, 0, len(routes))
	for _, r := range routes {
		busiest = append(busiest, r)
	}
	slices.SortFunc(busiest, func(a, b *Route) int {
		if a.count != b.count {
			return int(b.count - a.count)
		}
		return strings.Compare(a.name, b.name)
	})
	for _, r := range busiest[:min(5, len(busiest))] {
		fmt.Println(r.name, r.count, r.errors, r.total/r.count, r.worst)
	}
	worstHost, worstCount := "", int64(0)
	for host, c := range hosts {
		if c > worstCount || (c == worstCount && host < worstHost) {
			worstHost, worstCount = host, c
		}
	}
	hour := 0
	for h := 0; h < 24; h++ {
		if hours[h] > hours[hour] {
			hour = h
		}
	}
	fmt.Println(worstHost, worstCount, hour, hours[hour])
}
