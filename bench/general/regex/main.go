// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// regex in Go, written as main.dovy is, with a strings.Builder and the
// regexp package.

package main

import (
	"fmt"
	"os"
	"regexp"
	"strconv"
	"strings"
)

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	var text strings.Builder
	x := 1
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		switch k := x % 7; {
		case k == 0:
			text.WriteString("user" + strconv.Itoa(x%1000) + "@mail" + strconv.Itoa(x%50) + ".example.com ")
		case k == 1:
			text.WriteString("2026-12-" + strconv.Itoa(10+x%20) + " ")
		case k == 2:
			text.WriteString("call +33 6 " + strconv.Itoa(1000+x%9000) + " now ")
		default:
			text.WriteString("lorem ipsum dolor " + strconv.Itoa(x%100000) + " sit amet ")
		}
	}
	all := text.String()
	mails, mailBytes := 0, 0
	for _, m := range regexp.MustCompile(`[a-z0-9]+@[a-z0-9]+\.[a-z.]+`).FindAllString(all, -1) {
		mails++
		mailBytes += len(m)
	}
	days := 0
	for _, m := range regexp.MustCompile(`([0-9]{4})-([0-9]{2})-([0-9]{2})`).FindAllStringSubmatch(all, -1) {
		d, _ := strconv.Atoi(m[3])
		days += d
	}
	words, digits := 0, 0
	for _, m := range regexp.MustCompile(`(lorem|dolor|amet) ([0-9]+)`).FindAllStringSubmatch(all, -1) {
		words++
		digits += len(m[2])
	}
	fmt.Println(len(all), mails, mailBytes, days, words, digits)
}
