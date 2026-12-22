/**
 * Program IDL in camelCase format in order to be used in JS/TS.
 *
 * Note that this is only a type helper and is not the actual IDL. The original
 * IDL can be found at `target/idl/vouch.json`.
 */
export type Vouch = {
  "address": "LUGef4EP4QPEsB6YX2k6qFYAzsVigat6wRmjjDJ1P5L",
  "metadata": {
    "name": "vouch",
    "version": "0.1.0",
    "spec": "0.1.0",
    "description": "LUG: borrow SOL against pump.fun coins (lug.fun)"
  },
  "instructions": [
    {
      "name": "accrueDiamondFee",
      "discriminator": [
        189,
        55,
        42,
        55,
        12,
        176,
        51,
        11
      ],
      "accounts": [
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "addCollateral",
      "discriminator": [
        127,
        82,
        121,
        42,
        161,
        176,
        249,
        206
      ],
      "accounts": [
        {
          "name": "borrower",
          "signer": true,
          "relations": [
            "loan"
          ]
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "diamond",
          "docs": [
            "F-1 bound, which protects the Flex liquidation window"
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "tokenProgram"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "bidAuction",
      "discriminator": [
        174,
        254,
        177,
        29,
        20,
        29,
        217,
        156
      ],
      "accounts": [
        {
          "name": "bidder",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "px.market.mint",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "diamond",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "bidderToken",
          "writable": true
        },
        {
          "name": "borrower",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "borrowerStats",
          "docs": [
            "bad-debt counter for an inline write-off (R7-I5)"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "loan"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "docs": [
            "FreshBudget: first loss of a young-coin loan's write-off"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "maxTokens",
          "type": "u64"
        },
        {
          "name": "maxLamports",
          "type": "u64"
        }
      ]
    },
    {
      "name": "bidDiamondAuction",
      "discriminator": [
        158,
        67,
        86,
        230,
        223,
        136,
        23,
        6
      ],
      "accounts": [
        {
          "name": "bidder",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "px.market.mint",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "bidderToken",
          "writable": true
        },
        {
          "name": "borrower",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "treasury",
          "docs": [
            "treasury share of the grace fee a settling bid collects (R7-I2)"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "borrowerStats",
          "docs": [
            "bad-debt counter for an inline write-off (R7-I5)"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "diamondLoan"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "maxTokens",
          "type": "u64"
        },
        {
          "name": "maxLamports",
          "type": "u64"
        }
      ]
    },
    {
      "name": "blockWallet",
      "discriminator": [
        132,
        75,
        123,
        1,
        97,
        186,
        159,
        194
      ],
      "accounts": [
        {
          "name": "riskAttestor",
          "writable": true,
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "blocked",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  108,
                  111,
                  99,
                  107,
                  101,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "market"
              },
              {
                "kind": "arg",
                "path": "wallet"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "wallet",
          "type": "pubkey"
        },
        {
          "name": "reasonCode",
          "type": "u16"
        }
      ]
    },
    {
      "name": "cancelJuniorWithdraw",
      "discriminator": [
        84,
        159,
        28,
        132,
        216,
        21,
        13,
        198
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true,
          "relations": [
            "position",
            "unstake"
          ]
        },
        {
          "name": "pool",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "position",
          "writable": true
        },
        {
          "name": "unstake",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  106,
                  117,
                  110,
                  115,
                  116,
                  97,
                  107,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              },
              {
                "kind": "account",
                "path": "owner"
              }
            ]
          }
        }
      ],
      "args": []
    },
    {
      "name": "closeDiamond",
      "discriminator": [
        173,
        66,
        66,
        154,
        106,
        195,
        37,
        79
      ],
      "accounts": [
        {
          "name": "closer",
          "docs": [
            "anyone (L-8); tokens go to the borrower's canonical ATA unless the borrower signs"
          ],
          "signer": true
        },
        {
          "name": "borrower",
          "relations": [
            "loan"
          ]
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "loan"
          ]
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "loanLock",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  111,
                  97,
                  110,
                  95,
                  108,
                  111,
                  99,
                  107
                ]
              },
              {
                "kind": "account",
                "path": "market"
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "mint"
        },
        {
          "name": "rentPayer",
          "writable": true,
          "relations": [
            "loan"
          ]
        },
        {
          "name": "tokenProgram"
        }
      ],
      "args": []
    },
    {
      "name": "closeLoan",
      "discriminator": [
        96,
        114,
        111,
        204,
        149,
        228,
        235,
        124
      ],
      "accounts": [
        {
          "name": "closer",
          "docs": [
            "anyone (L-8: a settled loan must not keep its market from being reclaimed); tokens go",
            "to the borrower's own token account and rent to whoever paid it at open"
          ],
          "signer": true
        },
        {
          "name": "borrower",
          "relations": [
            "loan"
          ]
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "loan"
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "loanLock",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  111,
                  97,
                  110,
                  95,
                  108,
                  111,
                  99,
                  107
                ]
              },
              {
                "kind": "account",
                "path": "market"
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "mint"
        },
        {
          "name": "rentPayer",
          "writable": true,
          "relations": [
            "loan"
          ]
        },
        {
          "name": "tokenProgram"
        }
      ],
      "args": []
    },
    {
      "name": "collectTreasury",
      "discriminator": [
        48,
        255,
        226,
        214,
        221,
        81,
        222,
        65
      ],
      "accounts": [
        {
          "name": "admin",
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "docs": [
            "read only: in wind-down the treasury is collected last (§10.3)"
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "destination",
          "writable": true
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "completeBackingWithdraw",
      "discriminator": [
        11,
        76,
        105,
        98,
        194,
        83,
        3,
        118
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true,
          "relations": [
            "backing",
            "unstake"
          ]
        },
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "backing"
          ]
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "unstake",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  117,
                  110,
                  115,
                  116,
                  97,
                  107,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              },
              {
                "kind": "account",
                "path": "owner"
              }
            ]
          }
        }
      ],
      "args": []
    },
    {
      "name": "completeJuniorWithdraw",
      "discriminator": [
        187,
        139,
        91,
        252,
        31,
        170,
        26,
        91
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true,
          "relations": [
            "position",
            "unstake"
          ]
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "position",
          "writable": true
        },
        {
          "name": "unstake",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  106,
                  117,
                  110,
                  115,
                  116,
                  97,
                  107,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              },
              {
                "kind": "account",
                "path": "owner"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "crankPrices",
      "discriminator": [
        130,
        80,
        71,
        130,
        229,
        180,
        100,
        16
      ],
      "accounts": [
        {
          "name": "ammGlobal",
          "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
        },
        {
          "name": "ammFeeConfig",
          "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
        }
      ],
      "args": []
    },
    {
      "name": "depositBacking",
      "discriminator": [
        244,
        90,
        46,
        193,
        148,
        134,
        105,
        252
      ],
      "accounts": [
        {
          "name": "depositor",
          "writable": true,
          "signer": true
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "backing.mint",
                "account": "backing"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "lamports",
          "type": "u64"
        }
      ]
    },
    {
      "name": "depositJunior",
      "discriminator": [
        4,
        71,
        156,
        106,
        25,
        232,
        177,
        157
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "position",
          "writable": true
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tranche",
          "type": "u8"
        },
        {
          "name": "lamports",
          "type": "u64"
        }
      ]
    },
    {
      "name": "depositSenior",
      "discriminator": [
        218,
        97,
        124,
        117,
        212,
        161,
        218,
        219
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "position",
          "writable": true
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tranche",
          "type": "u8"
        },
        {
          "name": "lamports",
          "type": "u64"
        }
      ]
    },
    {
      "name": "enterWindDown",
      "discriminator": [
        234,
        166,
        105,
        237,
        46,
        212,
        138,
        90
      ],
      "accounts": [
        {
          "name": "admin",
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        }
      ],
      "args": []
    },
    {
      "name": "executeProtection",
      "discriminator": [
        236,
        135,
        134,
        214,
        144,
        192,
        14,
        138
      ],
      "accounts": [
        {
          "name": "keeper",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "sale.market.mint",
                "account": "saleAccounts"
              }
            ]
          }
        },
        {
          "name": "sale",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool",
              "writable": true
            },
            {
              "name": "poolBaseVault",
              "writable": true
            },
            {
              "name": "poolQuoteVault",
              "writable": true
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "seller",
              "writable": true
            },
            {
              "name": "sellerBaseAta",
              "writable": true
            },
            {
              "name": "sellerWsolAta",
              "writable": true
            },
            {
              "name": "sellerUva",
              "writable": true
            },
            {
              "name": "buybackRecipientAta",
              "writable": true
            },
            {
              "name": "ammEventAuthority"
            },
            {
              "name": "ammProgram",
              "address": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"
            },
            {
              "name": "baseTokenProgram"
            },
            {
              "name": "quoteTokenProgram",
              "address": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
            },
            {
              "name": "wsolMint",
              "address": "So11111111111111111111111111111111111111112"
            },
            {
              "name": "associatedTokenProgram",
              "address": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
            },
            {
              "name": "systemProgram",
              "address": "11111111111111111111111111111111"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "diamond",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "sale.market",
                "account": "saleAccounts"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrower",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "freshBudget",
          "docs": [
            "FreshBudget: first loss of a young-coin loan's write-off"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "kind",
          "type": "u8"
        },
        {
          "name": "minPxQ64",
          "type": "u128"
        }
      ]
    },
    {
      "name": "extendLoan",
      "discriminator": [
        2,
        208,
        222,
        190,
        109,
        148,
        247,
        117
      ],
      "accounts": [
        {
          "name": "borrower",
          "signer": true,
          "relations": [
            "loan"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "diamond",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "docs": [
            "FreshBudget (young-coin loans): read for the young-debt gate (R9-L2)"
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "limits",
          "docs": [
            "built for the earlier layout only append it."
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  105,
                  109,
                  105,
                  116,
                  115
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "termDays",
          "type": "u16"
        }
      ]
    },
    {
      "name": "flagLiquidatable",
      "discriminator": [
        71,
        164,
        114,
        116,
        93,
        172,
        234,
        16
      ],
      "accounts": [
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "diamond",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        }
      ],
      "args": []
    },
    {
      "name": "fundFreshBudget",
      "discriminator": [
        203,
        103,
        224,
        130,
        73,
        156,
        127,
        153
      ],
      "accounts": [
        {
          "name": "funder",
          "writable": true,
          "signer": true
        },
        {
          "name": "pool",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "initBacking",
      "discriminator": [
        108,
        103,
        134,
        142,
        95,
        136,
        253,
        200
      ],
      "accounts": [
        {
          "name": "creator",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "ammPool"
        },
        {
          "name": "sharingConfig"
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "feeSink",
          "docs": [
            "data-less, system-owned; pre-funded with rent so small credits never fail"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  101,
                  101,
                  95,
                  115,
                  105,
                  110,
                  107
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "initialize",
      "discriminator": [
        175,
        175,
        109,
        31,
        13,
        152,
        155,
        237
      ],
      "accounts": [
        {
          "name": "deployer",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "program",
          "docs": [
            "Only the program's upgrade authority may initialize (anti front-run)."
          ],
          "address": "LUGef4EP4QPEsB6YX2k6qFYAzsVigat6wRmjjDJ1P5L"
        },
        {
          "name": "programData"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "initArgs"
            }
          }
        }
      ]
    },
    {
      "name": "liquidate",
      "docs": [
        "`min_px_q64`: the keeper's lowest acceptable average fill (lamports per base unit,",
        "q64.64) from its pre-send quote (R4-1); 0 = none."
      ],
      "discriminator": [
        223,
        179,
        226,
        125,
        48,
        46,
        39,
        74
      ],
      "accounts": [
        {
          "name": "keeper",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "sale.market.mint",
                "account": "saleAccounts"
              }
            ]
          }
        },
        {
          "name": "sale",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool",
              "writable": true
            },
            {
              "name": "poolBaseVault",
              "writable": true
            },
            {
              "name": "poolQuoteVault",
              "writable": true
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "seller",
              "writable": true
            },
            {
              "name": "sellerBaseAta",
              "writable": true
            },
            {
              "name": "sellerWsolAta",
              "writable": true
            },
            {
              "name": "sellerUva",
              "writable": true
            },
            {
              "name": "buybackRecipientAta",
              "writable": true
            },
            {
              "name": "ammEventAuthority"
            },
            {
              "name": "ammProgram",
              "address": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"
            },
            {
              "name": "baseTokenProgram"
            },
            {
              "name": "quoteTokenProgram",
              "address": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
            },
            {
              "name": "wsolMint",
              "address": "So11111111111111111111111111111111111111112"
            },
            {
              "name": "associatedTokenProgram",
              "address": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
            },
            {
              "name": "systemProgram",
              "address": "11111111111111111111111111111111"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "diamond",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "sale.market",
                "account": "saleAccounts"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrower",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "borrowerStats",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "loan"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "docs": [
            "FreshBudget: first loss of a young-coin loan's write-off"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "minPxQ64",
          "type": "u128"
        }
      ]
    },
    {
      "name": "listMarket",
      "discriminator": [
        161,
        93,
        3,
        53,
        190,
        113,
        67,
        32
      ],
      "accounts": [
        {
          "name": "admin",
          "writable": true,
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "mint"
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "mint"
              }
            ]
          }
        },
        {
          "name": "oracle",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  111,
                  114,
                  97,
                  99,
                  108,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "ammPool"
        },
        {
          "name": "poolBaseVault"
        },
        {
          "name": "poolQuoteVault"
        },
        {
          "name": "bondingCurve"
        },
        {
          "name": "ammGlobal",
          "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
        },
        {
          "name": "ammFeeConfig",
          "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
        },
        {
          "name": "seller",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  115,
                  101,
                  108,
                  108,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "sellerBaseAta"
        },
        {
          "name": "sellerWsolAta"
        },
        {
          "name": "sellerUva"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "listArgs"
            }
          }
        }
      ]
    },
    {
      "name": "markDiamondDefault",
      "discriminator": [
        162,
        84,
        87,
        70,
        15,
        70,
        118,
        14
      ],
      "accounts": [
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "migrateMarket",
      "discriminator": [
        201,
        113,
        181,
        120,
        217,
        60,
        109,
        203
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "market",
          "docs": [
            "[\"market\", mint] address (mint read from the account) checked in code"
          ],
          "writable": true
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "migrateOracle",
      "discriminator": [
        243,
        137,
        18,
        105,
        143,
        180,
        57,
        32
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "oracle",
          "docs": [
            "account is too short for AccountLoader)"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  111,
                  114,
                  97,
                  99,
                  108,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "migratePool",
      "discriminator": [
        55,
        170,
        171,
        123,
        210,
        69,
        39,
        172
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "pool",
          "docs": [
            "owner, discriminator and length checked in code"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "openDiamond",
      "discriminator": [
        115,
        150,
        78,
        111,
        129,
        54,
        6,
        189
      ],
      "accounts": [
        {
          "name": "borrower",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  108,
                  111,
                  97,
                  110
                ]
              },
              {
                "kind": "account",
                "path": "borrower"
              },
              {
                "kind": "account",
                "path": "px.market.mint",
                "account": "priceAccounts"
              },
              {
                "kind": "arg",
                "path": "args.loanId"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "loanLock",
          "docs": [
            "one open loan per wallet per market across Flex and Diamond (§3.6.2)"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  111,
                  97,
                  110,
                  95,
                  108,
                  111,
                  99,
                  107
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "borrowerStats",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "blocked",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  108,
                  111,
                  99,
                  107,
                  101,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "px.market.mint",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "associatedTokenProgram",
          "address": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "limits",
          "docs": [
            "built for the earlier layout only append it."
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  105,
                  109,
                  105,
                  116,
                  115
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "diamondOpenArgs"
            }
          }
        }
      ]
    },
    {
      "name": "openLoan",
      "discriminator": [
        49,
        29,
        234,
        76,
        192,
        61,
        108,
        20
      ],
      "accounts": [
        {
          "name": "payer",
          "docs": [
            "borrower or the relayer (gasless first borrow)"
          ],
          "writable": true,
          "signer": true
        },
        {
          "name": "borrower",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "loan",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  111,
                  97,
                  110
                ]
              },
              {
                "kind": "account",
                "path": "borrower"
              },
              {
                "kind": "account",
                "path": "px.market.mint",
                "account": "priceAccounts"
              },
              {
                "kind": "arg",
                "path": "args.loanId"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "loanLock",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  111,
                  97,
                  110,
                  95,
                  108,
                  111,
                  99,
                  107
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "borrowerStats",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "blocked",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  108,
                  111,
                  99,
                  107,
                  101,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              },
              {
                "kind": "account",
                "path": "borrower"
              }
            ]
          }
        },
        {
          "name": "backing",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "px.market.mint",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "diamond",
          "docs": [
            "part of the market totals, excluded from the Flex manipulation bounds (§3.7)"
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "docs": [
            "FreshBudget (young coins): read for the young-debt gate"
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "associatedTokenProgram",
          "address": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "limits",
          "docs": [
            "built for the earlier layout only append it."
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  105,
                  109,
                  105,
                  116,
                  115
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "openArgs"
            }
          }
        }
      ]
    },
    {
      "name": "processWithdrawals",
      "discriminator": [
        16,
        191,
        171,
        40,
        159,
        185,
        239,
        160
      ],
      "accounts": [
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "max",
          "type": "u8"
        }
      ]
    },
    {
      "name": "raiseDiamond",
      "discriminator": [
        254,
        26,
        9,
        213,
        164,
        127,
        179,
        217
      ],
      "accounts": [
        {
          "name": "admin",
          "writable": true,
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "diamondArgs"
            }
          }
        }
      ]
    },
    {
      "name": "raiseMarket",
      "discriminator": [
        97,
        123,
        107,
        198,
        88,
        59,
        104,
        239
      ],
      "accounts": [
        {
          "name": "admin",
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "raiseArgs"
            }
          }
        }
      ]
    },
    {
      "name": "reclaimMarket",
      "discriminator": [
        59,
        153,
        71,
        8,
        27,
        11,
        15,
        0
      ],
      "accounts": [
        {
          "name": "admin",
          "writable": true,
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "oracle",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  111,
                  114,
                  97,
                  99,
                  108,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "seller",
          "writable": true
        },
        {
          "name": "sellerBaseAta",
          "writable": true
        },
        {
          "name": "sellerWsolAta",
          "writable": true
        },
        {
          "name": "sellerUva",
          "writable": true
        },
        {
          "name": "ammEventAuthority"
        },
        {
          "name": "ammProgram",
          "address": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"
        },
        {
          "name": "baseTokenProgram"
        },
        {
          "name": "quoteTokenProgram",
          "address": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "mint",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "refreshFeeRoute",
      "discriminator": [
        71,
        93,
        247,
        225,
        134,
        203,
        65,
        28
      ],
      "accounts": [
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "sharingConfig"
        },
        {
          "name": "ammPool"
        },
        {
          "name": "bondingCurve"
        },
        {
          "name": "feeSink",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  101,
                  101,
                  95,
                  115,
                  105,
                  110,
                  107
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        }
      ],
      "args": []
    },
    {
      "name": "removeKeeper",
      "discriminator": [
        193,
        167,
        169,
        215,
        44,
        36,
        88,
        247
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "config",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "keeper",
          "type": "pubkey"
        }
      ]
    },
    {
      "name": "repay",
      "discriminator": [
        234,
        103,
        67,
        82,
        208,
        234,
        219,
        166
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "loan"
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "borrowerStats",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "loan"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "repayDiamond",
      "discriminator": [
        224,
        150,
        196,
        145,
        189,
        237,
        195,
        215
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "loan"
          ]
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "borrowerStats",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "diamondLoan"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "repayWithCollateral",
      "discriminator": [
        93,
        132,
        225,
        226,
        186,
        173,
        118,
        111
      ],
      "accounts": [
        {
          "name": "borrower",
          "writable": true,
          "signer": true,
          "relations": [
            "loan"
          ]
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "sale.market.mint",
                "account": "saleAccounts"
              }
            ]
          }
        },
        {
          "name": "sale",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool",
              "writable": true
            },
            {
              "name": "poolBaseVault",
              "writable": true
            },
            {
              "name": "poolQuoteVault",
              "writable": true
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "seller",
              "writable": true
            },
            {
              "name": "sellerBaseAta",
              "writable": true
            },
            {
              "name": "sellerWsolAta",
              "writable": true
            },
            {
              "name": "sellerUva",
              "writable": true
            },
            {
              "name": "buybackRecipientAta",
              "writable": true
            },
            {
              "name": "ammEventAuthority"
            },
            {
              "name": "ammProgram",
              "address": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"
            },
            {
              "name": "baseTokenProgram"
            },
            {
              "name": "quoteTokenProgram",
              "address": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
            },
            {
              "name": "wsolMint",
              "address": "So11111111111111111111111111111111111111112"
            },
            {
              "name": "associatedTokenProgram",
              "address": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
            },
            {
              "name": "systemProgram",
              "address": "11111111111111111111111111111111"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "freshBudget",
          "docs": [
            "FreshBudget: first loss of a young-coin loan's write-off"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "tokens",
          "type": "u64"
        },
        {
          "name": "maxSlippageBps",
          "type": "u16"
        },
        {
          "name": "minProceeds",
          "type": "u64"
        }
      ]
    },
    {
      "name": "requestBackingWithdraw",
      "discriminator": [
        12,
        102,
        195,
        68,
        253,
        147,
        224,
        37
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true,
          "relations": [
            "backing"
          ]
        },
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "backing"
          ]
        },
        {
          "name": "backing",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "unstake",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  117,
                  110,
                  115,
                  116,
                  97,
                  107,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              },
              {
                "kind": "account",
                "path": "owner"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "lamports",
          "type": "u64"
        }
      ]
    },
    {
      "name": "requestJuniorWithdraw",
      "discriminator": [
        54,
        250,
        169,
        131,
        167,
        175,
        129,
        113
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true,
          "relations": [
            "position"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "position",
          "writable": true
        },
        {
          "name": "unstake",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  106,
                  117,
                  110,
                  115,
                  116,
                  97,
                  107,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              },
              {
                "kind": "account",
                "path": "owner"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "shares",
          "type": "u128"
        }
      ]
    },
    {
      "name": "sellDiamondSlice",
      "discriminator": [
        4,
        13,
        180,
        21,
        152,
        90,
        194,
        159
      ],
      "accounts": [
        {
          "name": "keeper",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "sale.market.mint",
                "account": "saleAccounts"
              }
            ]
          }
        },
        {
          "name": "sale",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool",
              "writable": true
            },
            {
              "name": "poolBaseVault",
              "writable": true
            },
            {
              "name": "poolQuoteVault",
              "writable": true
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "seller",
              "writable": true
            },
            {
              "name": "sellerBaseAta",
              "writable": true
            },
            {
              "name": "sellerWsolAta",
              "writable": true
            },
            {
              "name": "sellerUva",
              "writable": true
            },
            {
              "name": "buybackRecipientAta",
              "writable": true
            },
            {
              "name": "ammEventAuthority"
            },
            {
              "name": "ammProgram",
              "address": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"
            },
            {
              "name": "baseTokenProgram"
            },
            {
              "name": "quoteTokenProgram",
              "address": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
            },
            {
              "name": "wsolMint",
              "address": "So11111111111111111111111111111111111111112"
            },
            {
              "name": "associatedTokenProgram",
              "address": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
            },
            {
              "name": "systemProgram",
              "address": "11111111111111111111111111111111"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "sale.market",
                "account": "saleAccounts"
              }
            ]
          }
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrower",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "treasury",
          "docs": [
            "treasury share of the grace fee a settling slice collects (R7-I2)"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "borrowerStats",
          "docs": [
            "bad-debt counter for an inline write-off (R7-I5)"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "diamondLoan"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "minPxQ64",
          "type": "u128"
        }
      ]
    },
    {
      "name": "setDiamondBook",
      "discriminator": [
        171,
        12,
        217,
        240,
        101,
        197,
        250,
        153
      ],
      "accounts": [
        {
          "name": "authority",
          "writable": true,
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "bookCapBps",
          "type": "u16"
        }
      ]
    },
    {
      "name": "setFreshSweep",
      "discriminator": [
        41,
        92,
        82,
        80,
        40,
        169,
        19,
        196
      ],
      "accounts": [
        {
          "name": "admin",
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "bps",
          "type": "u16"
        }
      ]
    },
    {
      "name": "setLimits",
      "discriminator": [
        207,
        50,
        250,
        67,
        211,
        33,
        70,
        91
      ],
      "accounts": [
        {
          "name": "payer",
          "docs": [
            "rent for the Limits PDA on the first call (the admin vault itself is fine)"
          ],
          "writable": true,
          "signer": true
        },
        {
          "name": "admin",
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "limits",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  108,
                  105,
                  109,
                  105,
                  116,
                  115
                ]
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "limitsArgs"
            }
          }
        }
      ]
    },
    {
      "name": "setManipK",
      "discriminator": [
        85,
        109,
        26,
        86,
        162,
        0,
        218,
        145
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "oracle",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  111,
                  114,
                  97,
                  99,
                  108,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "kBps",
          "type": "u16"
        }
      ]
    },
    {
      "name": "setParams",
      "discriminator": [
        27,
        234,
        178,
        52,
        147,
        2,
        187,
        141
      ],
      "accounts": [
        {
          "name": "admin",
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "paramsArgs"
            }
          }
        }
      ]
    },
    {
      "name": "setPause",
      "discriminator": [
        63,
        32,
        154,
        2,
        56,
        103,
        79,
        45
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "config",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "set",
          "type": "u16"
        },
        {
          "name": "clear",
          "type": "u16"
        },
        {
          "name": "rearm",
          "type": "bool"
        }
      ]
    },
    {
      "name": "setProtection",
      "discriminator": [
        170,
        199,
        130,
        200,
        40,
        198,
        55,
        172
      ],
      "accounts": [
        {
          "name": "borrower",
          "signer": true,
          "relations": [
            "loan"
          ]
        },
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "loan"
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "oracle",
          "docs": [
            "read only: the current-price band for the TP/SL bounds (H-1)"
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  111,
                  114,
                  97,
                  99,
                  108,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "rules",
          "type": {
            "defined": {
              "name": "protectionArgs"
            }
          }
        }
      ]
    },
    {
      "name": "setRoles",
      "discriminator": [
        119,
        86,
        129,
        161,
        55,
        23,
        250,
        12
      ],
      "accounts": [
        {
          "name": "admin",
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "rolesArgs"
            }
          }
        }
      ]
    },
    {
      "name": "settleBadDebt",
      "discriminator": [
        82,
        236,
        78,
        95,
        10,
        30,
        153,
        241
      ],
      "accounts": [
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "loan"
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "docs": [
            "FreshBudget: first loss of a young-coin loan's write-off"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "borrowerStats",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "loan"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "settleDiamond",
      "discriminator": [
        170,
        113,
        179,
        144,
        57,
        189,
        68,
        98
      ],
      "accounts": [
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "loan"
          ]
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "market"
              }
            ]
          }
        },
        {
          "name": "book",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100,
                  95,
                  98,
                  111,
                  111,
                  107
                ]
              }
            ]
          }
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "borrowerStats",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  111,
                  114,
                  114,
                  111,
                  119,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "loan.borrower",
                "account": "diamondLoan"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "startAuction",
      "discriminator": [
        255,
        2,
        149,
        136,
        148,
        125,
        65,
        195
      ],
      "accounts": [
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "diamond",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        }
      ],
      "args": []
    },
    {
      "name": "startDiamondAuction",
      "discriminator": [
        194,
        14,
        12,
        29,
        206,
        138,
        66,
        109
      ],
      "accounts": [
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "sweepFeeSink",
      "discriminator": [
        239,
        60,
        151,
        76,
        199,
        23,
        96,
        238
      ],
      "accounts": [
        {
          "name": "market",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          },
          "relations": [
            "backing"
          ]
        },
        {
          "name": "feeSink",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  101,
                  101,
                  95,
                  115,
                  105,
                  110,
                  107
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        },
        {
          "name": "pool",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "sweepToFresh",
      "discriminator": [
        96,
        96,
        101,
        24,
        179,
        130,
        63,
        211
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "tightenDiamond",
      "discriminator": [
        147,
        187,
        118,
        110,
        93,
        96,
        254,
        77
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "diamond",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "diamond.market",
                "account": "diamondMarket"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "diamondTightenArgs"
            }
          }
        }
      ]
    },
    {
      "name": "tightenMarket",
      "discriminator": [
        211,
        203,
        253,
        70,
        2,
        231,
        24,
        141
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "market",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  109,
                  97,
                  114,
                  107,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "market.mint",
                "account": "market"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "args",
          "type": {
            "defined": {
              "name": "tightenArgs"
            }
          }
        }
      ]
    },
    {
      "name": "unblockWallet",
      "discriminator": [
        123,
        52,
        119,
        61,
        139,
        43,
        126,
        73
      ],
      "accounts": [
        {
          "name": "admin",
          "writable": true,
          "signer": true,
          "relations": [
            "config"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "blocked",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  108,
                  111,
                  99,
                  107,
                  101,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "blocked.market",
                "account": "blockedWallet"
              },
              {
                "kind": "account",
                "path": "blocked.wallet",
                "account": "blockedWallet"
              }
            ]
          }
        }
      ],
      "args": []
    },
    {
      "name": "windDownClaim",
      "discriminator": [
        170,
        26,
        196,
        206,
        37,
        19,
        244,
        214
      ],
      "accounts": [
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "position",
          "writable": true
        },
        {
          "name": "owner",
          "writable": true,
          "relations": [
            "position"
          ]
        },
        {
          "name": "juniorUnstake",
          "docs": [
            "when it exists, ignored for senior claims"
          ],
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  106,
                  117,
                  110,
                  115,
                  116,
                  97,
                  107,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              },
              {
                "kind": "account",
                "path": "owner"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tranche",
          "type": "u8"
        }
      ]
    },
    {
      "name": "windDownDistribute",
      "discriminator": [
        90,
        197,
        147,
        125,
        49,
        131,
        253,
        231
      ],
      "accounts": [
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "insurance",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  105,
                  110,
                  115,
                  117,
                  114,
                  97,
                  110,
                  99,
                  101
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "windDownSweepBacking",
      "discriminator": [
        0,
        132,
        214,
        92,
        29,
        11,
        158,
        168
      ],
      "accounts": [
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "backing",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  98,
                  97,
                  99,
                  107,
                  105,
                  110,
                  103
                ]
              },
              {
                "kind": "arg",
                "path": "mint"
              }
            ]
          }
        }
      ],
      "args": [
        {
          "name": "mint",
          "type": "pubkey"
        }
      ]
    },
    {
      "name": "windDownSweepFresh",
      "discriminator": [
        63,
        93,
        232,
        124,
        135,
        41,
        132,
        1
      ],
      "accounts": [
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "withdrawCollateral",
      "discriminator": [
        115,
        135,
        168,
        106,
        139,
        214,
        138,
        150
      ],
      "accounts": [
        {
          "name": "borrower",
          "signer": true,
          "relations": [
            "loan"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "px",
          "accounts": [
            {
              "name": "market",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      109,
                      97,
                      114,
                      107,
                      101,
                      116
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market.mint",
                    "account": "market"
                  }
                ]
              }
            },
            {
              "name": "oracle",
              "writable": true,
              "pda": {
                "seeds": [
                  {
                    "kind": "const",
                    "value": [
                      111,
                      114,
                      97,
                      99,
                      108,
                      101
                    ]
                  },
                  {
                    "kind": "account",
                    "path": "market"
                  }
                ]
              }
            },
            {
              "name": "ammPool"
            },
            {
              "name": "poolBaseVault"
            },
            {
              "name": "poolQuoteVault"
            },
            {
              "name": "mint"
            },
            {
              "name": "ammGlobal",
              "address": "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
            },
            {
              "name": "ammFeeConfig",
              "address": "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
            },
            {
              "name": "lpMint"
            }
          ]
        },
        {
          "name": "loan",
          "writable": true
        },
        {
          "name": "diamond",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  100,
                  105,
                  97,
                  109,
                  111,
                  110,
                  100
                ]
              },
              {
                "kind": "account",
                "path": "px.market",
                "account": "priceAccounts"
              }
            ]
          }
        },
        {
          "name": "loanVault",
          "writable": true
        },
        {
          "name": "borrowerToken",
          "writable": true
        },
        {
          "name": "tokenProgram"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "withdrawFresh",
      "discriminator": [
        142,
        115,
        186,
        157,
        230,
        42,
        80,
        69
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "treasury",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  116,
                  114,
                  101,
                  97,
                  115,
                  117,
                  114,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "freshBudget",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  102,
                  114,
                  101,
                  115,
                  104,
                  95,
                  98,
                  117,
                  100,
                  103,
                  101,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    },
    {
      "name": "withdrawSenior",
      "discriminator": [
        250,
        50,
        217,
        86,
        21,
        204,
        134,
        99
      ],
      "accounts": [
        {
          "name": "owner",
          "writable": true,
          "signer": true,
          "relations": [
            "position"
          ]
        },
        {
          "name": "config",
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  99,
                  111,
                  110,
                  102,
                  105,
                  103
                ]
              }
            ]
          }
        },
        {
          "name": "pool",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108
                ]
              }
            ]
          }
        },
        {
          "name": "poolVault",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  112,
                  111,
                  111,
                  108,
                  95,
                  118,
                  97,
                  117,
                  108,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              }
            ]
          }
        },
        {
          "name": "position",
          "writable": true
        },
        {
          "name": "request",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  119,
                  114,
                  101,
                  113
                ]
              },
              {
                "kind": "account",
                "path": "pool"
              },
              {
                "kind": "account",
                "path": "pool.queue.tailSeq",
                "account": "pool"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "shares",
          "type": "u128"
        }
      ]
    }
  ],
  "accounts": [
    {
      "name": "backing",
      "discriminator": [
        183,
        154,
        102,
        51,
        83,
        11,
        152,
        65
      ]
    },
    {
      "name": "backingUnstake",
      "discriminator": [
        96,
        253,
        37,
        173,
        82,
        226,
        176,
        51
      ]
    },
    {
      "name": "blockedWallet",
      "discriminator": [
        252,
        196,
        226,
        158,
        106,
        31,
        108,
        14
      ]
    },
    {
      "name": "borrower",
      "discriminator": [
        16,
        108,
        79,
        55,
        224,
        190,
        158,
        199
      ]
    },
    {
      "name": "config",
      "discriminator": [
        155,
        12,
        170,
        224,
        30,
        250,
        204,
        130
      ]
    },
    {
      "name": "diamondBook",
      "discriminator": [
        65,
        16,
        171,
        241,
        9,
        164,
        109,
        156
      ]
    },
    {
      "name": "diamondLoan",
      "discriminator": [
        183,
        39,
        117,
        21,
        92,
        228,
        180,
        74
      ]
    },
    {
      "name": "diamondMarket",
      "discriminator": [
        168,
        150,
        74,
        79,
        192,
        88,
        215,
        194
      ]
    },
    {
      "name": "juniorUnstake",
      "discriminator": [
        242,
        221,
        22,
        35,
        109,
        144,
        11,
        70
      ]
    },
    {
      "name": "lenderPosition",
      "discriminator": [
        165,
        98,
        244,
        204,
        209,
        158,
        88,
        19
      ]
    },
    {
      "name": "limits",
      "discriminator": [
        242,
        54,
        149,
        118,
        118,
        25,
        185,
        129
      ]
    },
    {
      "name": "loan",
      "discriminator": [
        20,
        195,
        70,
        117,
        165,
        227,
        182,
        1
      ]
    },
    {
      "name": "loanLock",
      "discriminator": [
        57,
        179,
        140,
        113,
        120,
        137,
        16,
        252
      ]
    },
    {
      "name": "market",
      "discriminator": [
        219,
        190,
        213,
        55,
        0,
        227,
        198,
        154
      ]
    },
    {
      "name": "oracle",
      "discriminator": [
        139,
        194,
        131,
        179,
        140,
        179,
        229,
        244
      ]
    },
    {
      "name": "pool",
      "discriminator": [
        241,
        154,
        109,
        4,
        17,
        177,
        109,
        188
      ]
    }
  ],
  "events": [
    {
      "name": "auctionBid",
      "discriminator": [
        113,
        186,
        124,
        132,
        210,
        152,
        98,
        191
      ]
    },
    {
      "name": "auctionStarted",
      "discriminator": [
        126,
        97,
        193,
        56,
        72,
        162,
        162,
        64
      ]
    },
    {
      "name": "backingChanged",
      "discriminator": [
        199,
        119,
        108,
        223,
        163,
        167,
        118,
        134
      ]
    },
    {
      "name": "backingSpilled",
      "discriminator": [
        18,
        171,
        38,
        61,
        177,
        32,
        167,
        217
      ]
    },
    {
      "name": "backingSwept",
      "discriminator": [
        253,
        180,
        35,
        166,
        207,
        70,
        106,
        26
      ]
    },
    {
      "name": "badDebt",
      "discriminator": [
        192,
        33,
        54,
        41,
        223,
        158,
        37,
        34
      ]
    },
    {
      "name": "collateralAdded",
      "discriminator": [
        172,
        68,
        58,
        249,
        157,
        64,
        74,
        141
      ]
    },
    {
      "name": "collateralWithdrawn",
      "discriminator": [
        51,
        224,
        133,
        106,
        74,
        173,
        72,
        82
      ]
    },
    {
      "name": "deposited",
      "discriminator": [
        111,
        141,
        26,
        45,
        161,
        35,
        100,
        57
      ]
    },
    {
      "name": "diamondAuctionBid",
      "discriminator": [
        36,
        183,
        58,
        34,
        90,
        28,
        198,
        180
      ]
    },
    {
      "name": "diamondAuctionStarted",
      "discriminator": [
        2,
        63,
        95,
        144,
        223,
        50,
        240,
        223
      ]
    },
    {
      "name": "diamondBookSet",
      "discriminator": [
        145,
        63,
        101,
        194,
        198,
        222,
        154,
        79
      ]
    },
    {
      "name": "diamondClosed",
      "discriminator": [
        252,
        204,
        125,
        128,
        19,
        170,
        191,
        107
      ]
    },
    {
      "name": "diamondDefaulted",
      "discriminator": [
        27,
        55,
        78,
        153,
        203,
        27,
        5,
        24
      ]
    },
    {
      "name": "diamondFeeEarned",
      "discriminator": [
        179,
        248,
        147,
        250,
        225,
        15,
        65,
        163
      ]
    },
    {
      "name": "diamondMarketSet",
      "discriminator": [
        80,
        150,
        244,
        6,
        235,
        233,
        92,
        31
      ]
    },
    {
      "name": "diamondOpened",
      "discriminator": [
        169,
        177,
        118,
        221,
        138,
        46,
        209,
        116
      ]
    },
    {
      "name": "diamondRecovered",
      "discriminator": [
        87,
        76,
        39,
        220,
        124,
        249,
        179,
        119
      ]
    },
    {
      "name": "diamondRepaid",
      "discriminator": [
        64,
        67,
        187,
        131,
        107,
        46,
        117,
        230
      ]
    },
    {
      "name": "diamondSliceSold",
      "discriminator": [
        140,
        85,
        241,
        43,
        239,
        74,
        92,
        134
      ]
    },
    {
      "name": "diamondSurrendered",
      "discriminator": [
        68,
        105,
        91,
        149,
        174,
        77,
        43,
        242
      ]
    },
    {
      "name": "extended",
      "discriminator": [
        5,
        76,
        91,
        44,
        187,
        214,
        114,
        165
      ]
    },
    {
      "name": "feeRouteChanged",
      "discriminator": [
        39,
        178,
        158,
        95,
        241,
        76,
        208,
        131
      ]
    },
    {
      "name": "flagged",
      "discriminator": [
        172,
        99,
        137,
        6,
        66,
        30,
        69,
        5
      ]
    },
    {
      "name": "freshBudgetMoved",
      "discriminator": [
        223,
        69,
        94,
        7,
        0,
        41,
        131,
        26
      ]
    },
    {
      "name": "initialized",
      "discriminator": [
        208,
        213,
        115,
        98,
        115,
        82,
        201,
        209
      ]
    },
    {
      "name": "juniorWithdrawRequested",
      "discriminator": [
        61,
        212,
        215,
        186,
        193,
        208,
        132,
        186
      ]
    },
    {
      "name": "keeperRemoved",
      "discriminator": [
        121,
        177,
        200,
        195,
        205,
        188,
        62,
        128
      ]
    },
    {
      "name": "layoutMigrated",
      "discriminator": [
        63,
        59,
        117,
        56,
        190,
        92,
        16,
        129
      ]
    },
    {
      "name": "limitsSet",
      "discriminator": [
        53,
        198,
        194,
        145,
        146,
        149,
        189,
        127
      ]
    },
    {
      "name": "liquidated",
      "discriminator": [
        231,
        57,
        55,
        75,
        0,
        170,
        246,
        68
      ]
    },
    {
      "name": "loanClosed",
      "discriminator": [
        224,
        57,
        252,
        104,
        104,
        185,
        224,
        107
      ]
    },
    {
      "name": "loanOpened",
      "discriminator": [
        66,
        100,
        157,
        177,
        1,
        226,
        123,
        151
      ]
    },
    {
      "name": "manipKSet",
      "discriminator": [
        27,
        132,
        40,
        95,
        147,
        200,
        139,
        10
      ]
    },
    {
      "name": "marketListed",
      "discriminator": [
        29,
        11,
        143,
        239,
        139,
        12,
        79,
        19
      ]
    },
    {
      "name": "marketRaised",
      "discriminator": [
        79,
        188,
        218,
        231,
        228,
        184,
        236,
        130
      ]
    },
    {
      "name": "marketReclaimed",
      "discriminator": [
        83,
        185,
        163,
        144,
        35,
        31,
        238,
        43
      ]
    },
    {
      "name": "marketTightened",
      "discriminator": [
        154,
        166,
        138,
        188,
        125,
        171,
        139,
        99
      ]
    },
    {
      "name": "oracleMigrated",
      "discriminator": [
        106,
        39,
        45,
        31,
        85,
        1,
        29,
        8
      ]
    },
    {
      "name": "paramsSet",
      "discriminator": [
        57,
        111,
        33,
        252,
        120,
        76,
        98,
        245
      ]
    },
    {
      "name": "paused",
      "discriminator": [
        172,
        248,
        5,
        253,
        49,
        255,
        255,
        232
      ]
    },
    {
      "name": "priceObserved",
      "discriminator": [
        124,
        77,
        145,
        27,
        60,
        209,
        156,
        248
      ]
    },
    {
      "name": "protectionExecuted",
      "discriminator": [
        226,
        54,
        23,
        80,
        253,
        91,
        190,
        175
      ]
    },
    {
      "name": "protectionSet",
      "discriminator": [
        85,
        187,
        36,
        64,
        195,
        98,
        226,
        124
      ]
    },
    {
      "name": "repaid",
      "discriminator": [
        38,
        248,
        231,
        7,
        150,
        164,
        172,
        23
      ]
    },
    {
      "name": "rolesSet",
      "discriminator": [
        214,
        13,
        236,
        87,
        106,
        220,
        125,
        38
      ]
    },
    {
      "name": "treasuryCollected",
      "discriminator": [
        116,
        28,
        13,
        151,
        232,
        65,
        52,
        34
      ]
    },
    {
      "name": "walletBlocked",
      "discriminator": [
        41,
        185,
        234,
        194,
        160,
        147,
        87,
        45
      ]
    },
    {
      "name": "windDown",
      "discriminator": [
        53,
        85,
        151,
        235,
        85,
        224,
        101,
        236
      ]
    },
    {
      "name": "windDownClaimed",
      "discriminator": [
        32,
        198,
        255,
        119,
        126,
        19,
        161,
        146
      ]
    },
    {
      "name": "windDownDistributed",
      "discriminator": [
        202,
        72,
        135,
        58,
        140,
        196,
        199,
        206
      ]
    },
    {
      "name": "withdrawPaid",
      "discriminator": [
        41,
        27,
        157,
        110,
        34,
        0,
        72,
        53
      ]
    },
    {
      "name": "withdrawQueued",
      "discriminator": [
        219,
        205,
        253,
        21,
        86,
        2,
        60,
        111
      ]
    },
    {
      "name": "withdrawn",
      "discriminator": [
        20,
        89,
        223,
        198,
        194,
        124,
        219,
        13
      ]
    }
  ],
  "errors": [
    {
      "code": 6000,
      "name": "mathOverflow",
      "msg": "math overflow"
    },
    {
      "code": 6001,
      "name": "unauthorized",
      "msg": "signer lacks the required role"
    },
    {
      "code": 6002,
      "name": "paramOutOfBounds",
      "msg": "parameter outside hard-coded bounds"
    },
    {
      "code": 6003,
      "name": "paused",
      "msg": "scope is paused"
    },
    {
      "code": 6004,
      "name": "windDown",
      "msg": "protocol is winding down"
    },
    {
      "code": 6005,
      "name": "badPause",
      "msg": "pause scope or duration not allowed"
    },
    {
      "code": 6006,
      "name": "outsideLpDisabled",
      "msg": "outside LP deposits are disabled"
    },
    {
      "code": 6007,
      "name": "zeroAmount",
      "msg": "amount must be greater than zero"
    },
    {
      "code": 6008,
      "name": "insufficientShares",
      "msg": "insufficient shares"
    },
    {
      "code": 6009,
      "name": "insufficientLiquidity",
      "msg": "insufficient free liquidity"
    },
    {
      "code": 6010,
      "name": "queueOrder",
      "msg": "withdraw request out of order"
    },
    {
      "code": 6011,
      "name": "cooldown",
      "msg": "cooldown not finished"
    },
    {
      "code": 6012,
      "name": "utilizationTooHigh",
      "msg": "utilization too high"
    },
    {
      "code": 6013,
      "name": "badOwner",
      "msg": "account is not owned by the expected program"
    },
    {
      "code": 6014,
      "name": "badDiscriminator",
      "msg": "account discriminator mismatch"
    },
    {
      "code": 6015,
      "name": "badAddress",
      "msg": "account address mismatch"
    },
    {
      "code": 6016,
      "name": "accountTooShort",
      "msg": "account data too short"
    },
    {
      "code": 6017,
      "name": "notCanonicalPool",
      "msg": "pool is not the canonical PumpSwap pool"
    },
    {
      "code": 6018,
      "name": "quoteNotWsol",
      "msg": "quote mint must be WSOL"
    },
    {
      "code": 6019,
      "name": "ineligibleMint",
      "msg": "mint is not eligible collateral"
    },
    {
      "code": 6020,
      "name": "badExtension",
      "msg": "token-2022 extension not on the allowlist"
    },
    {
      "code": 6021,
      "name": "fingerprintChanged",
      "msg": "mint extension set changed since listing"
    },
    {
      "code": 6022,
      "name": "authorityPresent",
      "msg": "mint or freeze authority present"
    },
    {
      "code": 6023,
      "name": "mayhemIneligible",
      "msg": "mayhem-mode coins are ineligible"
    },
    {
      "code": 6024,
      "name": "cashbackIneligible",
      "msg": "cashback coins are ineligible"
    },
    {
      "code": 6025,
      "name": "vouchMintForbidden",
      "msg": "the $LUG mint can never be collateral"
    },
    {
      "code": 6026,
      "name": "reserveTooLow",
      "msg": "pool real SOL reserve below the gate"
    },
    {
      "code": 6027,
      "name": "badSellerAccounts",
      "msg": "seller accounts are missing or invalid"
    },
    {
      "code": 6028,
      "name": "curveNotComplete",
      "msg": "bonding curve is not complete"
    },
    {
      "code": 6029,
      "name": "marketNotActive",
      "msg": "market is not active"
    },
    {
      "code": 6030,
      "name": "borrowHold",
      "msg": "market borrow hold active"
    },
    {
      "code": 6031,
      "name": "notSeasoned",
      "msg": "pool reserve gate not held (R below 150 SOL on the last observations)"
    },
    {
      "code": 6032,
      "name": "tooYoung",
      "msg": "unused: the coin-age gate was removed (owner spec 2026-12-14); kept so later error codes do not move"
    },
    {
      "code": 6033,
      "name": "staleOracle",
      "msg": "oracle observation stale"
    },
    {
      "code": 6034,
      "name": "spotTwapDeviation",
      "msg": "spot deviates from TWAP"
    },
    {
      "code": 6035,
      "name": "borrowLimit",
      "msg": "loan exceeds borrow limit"
    },
    {
      "code": 6036,
      "name": "debtCap",
      "msg": "debt cap exceeded"
    },
    {
      "code": 6037,
      "name": "collateralCap",
      "msg": "collateral cap exceeded"
    },
    {
      "code": 6038,
      "name": "walletCap",
      "msg": "wallet cap exceeded"
    },
    {
      "code": 6039,
      "name": "loanCap",
      "msg": "per-loan cap exceeded"
    },
    {
      "code": 6040,
      "name": "growthWindow",
      "msg": "hourly growth window exceeded"
    },
    {
      "code": 6041,
      "name": "bookCap",
      "msg": "book cap exceeded"
    },
    {
      "code": 6042,
      "name": "juniorTooSmall",
      "msg": "junior tranche below minimum"
    },
    {
      "code": 6043,
      "name": "queuePriority",
      "msg": "withdrawal queue has priority"
    },
    {
      "code": 6044,
      "name": "badTerm",
      "msg": "term not allowed"
    },
    {
      "code": 6045,
      "name": "principalTooSmall",
      "msg": "principal below minimum"
    },
    {
      "code": 6046,
      "name": "insiderIneligible",
      "msg": "insider share makes coin ineligible"
    },
    {
      "code": 6047,
      "name": "walletBlocked",
      "msg": "wallet is blocked for this market"
    },
    {
      "code": 6048,
      "name": "noCollateral",
      "msg": "no collateral received"
    },
    {
      "code": 6049,
      "name": "badLoanStatus",
      "msg": "loan status does not allow this"
    },
    {
      "code": 6050,
      "name": "debtOutstanding",
      "msg": "loan still has debt"
    },
    {
      "code": 6051,
      "name": "healthy",
      "msg": "loan is healthy"
    },
    {
      "code": 6052,
      "name": "sameSlot",
      "msg": "liquidation must land in a later slot than the flag"
    },
    {
      "code": 6053,
      "name": "notConfirmed",
      "msg": "no prior-slot confirmation"
    },
    {
      "code": 6054,
      "name": "notSellable",
      "msg": "amount not sellable against pool reserves"
    },
    {
      "code": 6055,
      "name": "slippage",
      "msg": "sale proceeds below minimum"
    },
    {
      "code": 6056,
      "name": "sellerDirty",
      "msg": "seller token accounts dirty after sale"
    },
    {
      "code": 6057,
      "name": "badBuybackRecipient",
      "msg": "buyback fee recipient not in GlobalConfig"
    },
    {
      "code": 6058,
      "name": "auctionNotReady",
      "msg": "auction not allowed yet"
    },
    {
      "code": 6059,
      "name": "auctionPrice",
      "msg": "auction price above bidder limit"
    },
    {
      "code": 6060,
      "name": "badProtection",
      "msg": "protection rule invalid"
    },
    {
      "code": 6061,
      "name": "protectionNotTriggered",
      "msg": "protection rule not armed or not triggered"
    },
    {
      "code": 6062,
      "name": "notTightening",
      "msg": "tighten-only role cannot loosen"
    },
    {
      "code": 6063,
      "name": "raiseLimit",
      "msg": "raise limited to 2x per 24h"
    },
    {
      "code": 6064,
      "name": "venueDisabled",
      "msg": "pump venue disabled"
    },
    {
      "code": 6065,
      "name": "feeRouteInvalid",
      "msg": "fee route check failed"
    },
    {
      "code": 6066,
      "name": "backingLocked",
      "msg": "backing withdrawal exceeds free backing"
    },
    {
      "code": 6067,
      "name": "marketBusy",
      "msg": "market still has exposure"
    },
    {
      "code": 6068,
      "name": "juniorEpoch",
      "msg": "junior tranche wiped; position void"
    },
    {
      "code": 6069,
      "name": "tooManyMarkets",
      "msg": "too many markets in one crank"
    },
    {
      "code": 6070,
      "name": "invariant",
      "msg": "invariant violated"
    },
    {
      "code": 6071,
      "name": "dislocationBudget",
      "msg": "dislocation budget for TWAP-confirmed sales used up in this window"
    },
    {
      "code": 6072,
      "name": "manipulationCap",
      "msg": "market collateral above the manipulation cap"
    },
    {
      "code": 6073,
      "name": "oracleNotMigrated",
      "msg": "oracle account needs migrate_oracle"
    },
    {
      "code": 6074,
      "name": "notDistributing",
      "msg": "not in wind-down distribution"
    },
    {
      "code": 6075,
      "name": "saleCap",
      "msg": "sale-time manipulation cap for this market used up in this window"
    },
    {
      "code": 6076,
      "name": "lpNotLocked",
      "msg": "more than 1% of the pool's LP is outstanding"
    },
    {
      "code": 6077,
      "name": "selfRepayRaisesLtv",
      "msg": "self-repay would raise the loan's LTV"
    },
    {
      "code": 6078,
      "name": "treasuryLast",
      "msg": "wind-down: the treasury is returned last (debt and insurance must be 0)"
    },
    {
      "code": 6079,
      "name": "liveLoanTerms",
      "msg": "open loans: LT/LT_full may only rise and the tier cannot change"
    },
    {
      "code": 6080,
      "name": "diamondDisabled",
      "msg": "Diamond is not enabled for this market"
    },
    {
      "code": 6081,
      "name": "diamondTier",
      "msg": "Diamond is offered on L1 markets only"
    },
    {
      "code": 6082,
      "name": "diamondBookCap",
      "msg": "Diamond book cap (share of pool capital, or 2 × insurance) reached"
    },
    {
      "code": 6083,
      "name": "diamondFee",
      "msg": "upfront fee above the borrower's max_fee"
    },
    {
      "code": 6084,
      "name": "notMatured",
      "msg": "loan not past maturity plus grace"
    },
    {
      "code": 6085,
      "name": "sliceSpacing",
      "msg": "default slices are spaced per market"
    },
    {
      "code": 6086,
      "name": "dislocationBrake",
      "msg": "dislocation brake: spot too far under the stable TWAP"
    },
    {
      "code": 6087,
      "name": "diamondFloor",
      "msg": "Diamond floor: no forced sale below the price that pays the remaining payoff"
    },
    {
      "code": 6088,
      "name": "auctionOver",
      "msg": "the final Diamond auction round is over: settle to surrender the lot"
    },
    {
      "code": 6089,
      "name": "protectionTriggerTooClose",
      "msg": "take-profit must be ≥ 2% above and stop-loss ≥ 2% below the current price"
    },
    {
      "code": 6090,
      "name": "freshBudget",
      "msg": "young-coin loans need room in the FreshBudget: young debt after the loan exceeds it"
    }
  ],
  "types": [
    {
      "name": "adlRule",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "armed",
            "type": "bool"
          },
          {
            "name": "triggerBps",
            "type": "u16"
          },
          {
            "name": "targetBps",
            "type": "u16"
          }
        ]
      }
    },
    {
      "name": "auctionBid",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "priceQ64",
            "type": "u128"
          },
          {
            "name": "tokens",
            "type": "u64"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "bidder",
            "type": "pubkey"
          },
          {
            "name": "debtRepaid",
            "type": "u64"
          },
          {
            "name": "surplusLamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "auctionStarted",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "priceQ64",
            "type": "u128"
          },
          {
            "name": "tokens",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "auctionState",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "startTs",
            "type": "i64"
          },
          {
            "name": "startPriceQ64",
            "type": "u128"
          },
          {
            "name": "lotRemaining",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "backing",
      "docs": [
        "Creator-backed first-loss pool for one coin (§5.7). Lamports above rent",
        "are the backing balance."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "owner",
            "docs": [
              "initializer; the only wallet that can withdraw its own deposits"
            ],
            "type": "pubkey"
          },
          {
            "name": "depositedByCreator",
            "type": "u64"
          },
          {
            "name": "withdrawnByCreator",
            "type": "u64"
          },
          {
            "name": "routedIn",
            "type": "u64"
          },
          {
            "name": "balance",
            "type": "u64"
          },
          {
            "name": "required",
            "type": "u64"
          },
          {
            "name": "spilledOut",
            "type": "u64"
          },
          {
            "name": "lossesPaid",
            "type": "u64"
          },
          {
            "name": "feeSinkBump",
            "type": "u8"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "backingChanged",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "action",
            "docs": [
              "0 init, 1 deposit, 2 withdraw requested, 3 withdraw completed"
            ],
            "type": "u8"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "balance",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "backingSpilled",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "ok",
            "type": "bool"
          },
          {
            "name": "lamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "backingSwept",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "ok",
            "type": "bool"
          },
          {
            "name": "lamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "backingUnstake",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "requestedAt",
            "type": "i64"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "badDebt",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "amount",
            "type": "u64"
          },
          {
            "name": "fromPenalty",
            "type": "u64"
          },
          {
            "name": "fromBacking",
            "type": "u64"
          },
          {
            "name": "fromInsurance",
            "type": "u64"
          },
          {
            "name": "fromJunior",
            "type": "u64"
          },
          {
            "name": "fromSenior",
            "type": "u64"
          },
          {
            "name": "fromFresh",
            "docs": [
              "FreshBudget's part (young-coin Flex loans only), taken after the coin's Backing"
            ],
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "blockedWallet",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "wallet",
            "type": "pubkey"
          },
          {
            "name": "reasonCode",
            "type": "u16"
          },
          {
            "name": "createdAt",
            "type": "i64"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "borrower",
      "docs": [
        "Per-wallet credit history (§6.4)."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "wallet",
            "type": "pubkey"
          },
          {
            "name": "loansOpened",
            "type": "u64"
          },
          {
            "name": "loansRepaid",
            "type": "u64"
          },
          {
            "name": "repaidPrincipalLamports",
            "type": "u64"
          },
          {
            "name": "repaidLamportDays",
            "type": "u128"
          },
          {
            "name": "liquidations",
            "type": "u32"
          },
          {
            "name": "badDebtLamports",
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "breachKind",
      "type": {
        "kind": "enum",
        "variants": [
          {
            "name": "none"
          },
          {
            "name": "soft"
          },
          {
            "name": "hard"
          },
          {
            "name": "expiry"
          }
        ]
      }
    },
    {
      "name": "collateralAdded",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "tokens",
            "type": "u64"
          },
          {
            "name": "newCollateral",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "collateralWithdrawn",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "tokens",
            "type": "u64"
          },
          {
            "name": "newCollateral",
            "type": "u64"
          },
          {
            "name": "newDebt",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "config",
      "docs": [
        "Global roles, pause scopes and phase caps (SPEC §6.2, §6.4)."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "version",
            "type": "u16"
          },
          {
            "name": "admin",
            "type": "pubkey"
          },
          {
            "name": "guardian",
            "type": "pubkey"
          },
          {
            "name": "riskAttestor",
            "type": "pubkey"
          },
          {
            "name": "relayer",
            "type": "pubkey"
          },
          {
            "name": "keepers",
            "type": {
              "array": [
                "pubkey",
                8
              ]
            }
          },
          {
            "name": "lpAllowlist",
            "docs": [
              "LPs allowed to deposit while `outside_lp_enabled` is false (treasury, beta-0)"
            ],
            "type": {
              "array": [
                "pubkey",
                4
              ]
            }
          },
          {
            "name": "pauseFlags",
            "type": "u16"
          },
          {
            "name": "lpPauseUntil",
            "type": "i64"
          },
          {
            "name": "liqPauseUntil",
            "type": "i64"
          },
          {
            "name": "outsideLpEnabled",
            "type": "bool"
          },
          {
            "name": "windDown",
            "type": "bool"
          },
          {
            "name": "windDownAt",
            "type": "i64"
          },
          {
            "name": "vouchMint",
            "type": "pubkey"
          },
          {
            "name": "teamRegistryHash",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "maxLoan",
            "type": "u64"
          },
          {
            "name": "maxBook",
            "type": "u64"
          },
          {
            "name": "originationBps",
            "type": "u16"
          },
          {
            "name": "penaltyBps",
            "type": "u16"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "deposited",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "tranche",
            "type": "u8"
          },
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "sharePriceQ64",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "diamondArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "enabled",
            "type": "bool"
          },
          {
            "name": "ltvBps",
            "type": "u16"
          },
          {
            "name": "maxTermDays",
            "type": "u16"
          },
          {
            "name": "feeBps7d",
            "type": "u16"
          },
          {
            "name": "feeMinLamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondAuctionBid",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "priceQ64",
            "type": "u128"
          },
          {
            "name": "tokens",
            "type": "u64"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "bidder",
            "type": "pubkey"
          },
          {
            "name": "debtRepaid",
            "type": "u64"
          },
          {
            "name": "surplusLamports",
            "type": "u64"
          },
          {
            "name": "finalRound",
            "type": "bool"
          },
          {
            "name": "graceFee",
            "docs": [
              "grace fee paid out of the borrower's surplus (R7-I2); `surplus_lamports` is after it"
            ],
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondAuctionStarted",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "priceQ64",
            "type": "u128"
          },
          {
            "name": "tokens",
            "type": "u64"
          },
          {
            "name": "sellDisabled",
            "type": "bool"
          }
        ]
      }
    },
    {
      "name": "diamondBook",
      "docs": [
        "Global Diamond book (one per pool): Σ outstanding Diamond principal and its cap."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "principal",
            "docs": [
              "Σ outstanding Diamond principal (also inside Pool.total_principal, rate 0)"
            ],
            "type": "u64"
          },
          {
            "name": "bookCapBps",
            "docs": [
              "≤ DIAMOND_BOOK_MAX_BPS of pool capital (senior + junior assets)"
            ],
            "type": "u16"
          },
          {
            "name": "loansOpened",
            "type": "u64"
          },
          {
            "name": "loansDefaulted",
            "type": "u64"
          },
          {
            "name": "feesTotal",
            "type": "u64"
          },
          {
            "name": "lossesTotal",
            "type": "u64"
          },
          {
            "name": "unearned",
            "docs": [
              "lender share of upfront fees not yet earned (owner decision 3, D4-L1): cash in the",
              "pool vault outside `Pool.idle_lamports` and the tranche assets until booked"
            ],
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "diamondBookSet",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "oldCapBps",
            "type": "u16"
          },
          {
            "name": "bookCapBps",
            "type": "u16"
          },
          {
            "name": "by",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "diamondClosed",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "tokensReturned",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondDefaulted",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "debt",
            "type": "u64"
          },
          {
            "name": "collateralTokens",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondFeeEarned",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "lenders",
            "docs": [
              "lender share of the upfront fee booked by this call"
            ],
            "type": "u64"
          },
          {
            "name": "bookedTotal",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondLoan",
      "docs": [
        "One Diamond loan. Debt = `principal`, fixed (the fee was paid upfront); it only falls."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "borrower",
            "type": "pubkey"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "loanId",
            "type": "u64"
          },
          {
            "name": "collateral",
            "type": "u64"
          },
          {
            "name": "principal",
            "docs": [
              "remaining debt"
            ],
            "type": "u64"
          },
          {
            "name": "principalAtOpen",
            "type": "u64"
          },
          {
            "name": "feePaid",
            "type": "u64"
          },
          {
            "name": "feeLender",
            "docs": [
              "lender share of the fee, earned linearly over the term (`fee_lender_booked` so far)"
            ],
            "type": "u64"
          },
          {
            "name": "feeLenderBooked",
            "type": "u64"
          },
          {
            "name": "feeBps7d",
            "docs": [
              "fee rate at open (per 7 days): prices the grace fee"
            ],
            "type": "u16"
          },
          {
            "name": "graceFeeDue",
            "docs": [
              "grace fee accrued and not yet paid (owner decision 4), accrued up to `grace_ts`"
            ],
            "type": "u64"
          },
          {
            "name": "graceTs",
            "type": "i64"
          },
          {
            "name": "graceFeePaid",
            "type": "u64"
          },
          {
            "name": "openedAt",
            "type": "i64"
          },
          {
            "name": "termEnd",
            "type": "i64"
          },
          {
            "name": "pOrigQ64",
            "type": "u128"
          },
          {
            "name": "status",
            "type": {
              "defined": {
                "name": "diamondStatus"
              }
            }
          },
          {
            "name": "defaultedAt",
            "type": "i64"
          },
          {
            "name": "penaltyCollected",
            "docs": [
              "insurance + lender penalty portions collected (§6.10 step 1)"
            ],
            "type": "u64"
          },
          {
            "name": "penaltyBps",
            "docs": [
              "default penalty π, fixed at open (D4-L2)"
            ],
            "type": "u16"
          },
          {
            "name": "tokensSold",
            "type": "u64"
          },
          {
            "name": "proceedsTotal",
            "type": "u64"
          },
          {
            "name": "auction",
            "type": {
              "defined": {
                "name": "auctionState"
              }
            }
          },
          {
            "name": "auctionFinal",
            "docs": [
              "the termination round: decays to the cusp (never below the floor), never resets"
            ],
            "type": "bool"
          },
          {
            "name": "lastFillSlot",
            "docs": [
              "no auction fill in the slot that started or reset the auction"
            ],
            "type": "u64"
          },
          {
            "name": "lastSliceTs",
            "docs": [
              "last slice of this loan (the D4-L3 stall test)"
            ],
            "type": "i64"
          },
          {
            "name": "recoveryFloorQ64",
            "docs": [
              "after a surrender: the payoff price frozen at surrender; the senior and junior losses",
              "its write-off booked. Recovery restores the junior one while the same junior epoch",
              "holds the shares. `recover_senior` is reporting-only (no instruction reads it): senior's",
              "share of recovery refills insurance (D4-N3, R4c-2)"
            ],
            "type": "u128"
          },
          {
            "name": "recoverSenior",
            "type": "u64"
          },
          {
            "name": "recoverJunior",
            "type": "u64"
          },
          {
            "name": "surrenderEpoch",
            "type": "u32"
          },
          {
            "name": "recovered",
            "type": "u64"
          },
          {
            "name": "vault",
            "docs": [
              "ATA(diamond_loan, mint, mint_owner)"
            ],
            "type": "pubkey"
          },
          {
            "name": "rentPayer",
            "type": "pubkey"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "diamondMarket",
      "docs": [
        "Per-market Diamond settings and the Diamond part of the Market totals."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "enabled",
            "docs": [
              "off until `raise_diamond` turns it on (admin, timelocked)"
            ],
            "type": "bool"
          },
          {
            "name": "ltvBps",
            "type": "u16"
          },
          {
            "name": "maxTermDays",
            "type": "u16"
          },
          {
            "name": "feeBps7d",
            "docs": [
              "upfront fee per 7 days, pro-rated by term days"
            ],
            "type": "u16"
          },
          {
            "name": "feeMinLamports",
            "type": "u64"
          },
          {
            "name": "debt",
            "docs": [
              "Diamond part of Market.total_debt / Market.total_collateral"
            ],
            "type": "u64"
          },
          {
            "name": "collateral",
            "type": "u64"
          },
          {
            "name": "openLoans",
            "type": "u32"
          },
          {
            "name": "lastSliceTs",
            "docs": [
              "one default slice per market per DIAMOND_SLICE_SPACING_S"
            ],
            "type": "i64"
          },
          {
            "name": "windowStartTs",
            "docs": [
              "Diamond's own hourly growth window (§3.7), checked against the shared Market cap.",
              "`Market.window_*` counts Flex opens only, so a Diamond borrow (up to 25% of the",
              "§3.7 cap) cannot lock Flex (≈ k·f_a·R) out of the market for the hour."
            ],
            "type": "i64"
          },
          {
            "name": "windowNewDebt",
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "diamondMarketSet",
      "docs": [
        "`by_role`: 0 admin (raise_diamond), 1 guardian, 2 risk_attestor (tighten_diamond)."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "enabled",
            "type": "bool"
          },
          {
            "name": "ltvBps",
            "type": "u16"
          },
          {
            "name": "maxTermDays",
            "type": "u16"
          },
          {
            "name": "feeBps7d",
            "type": "u16"
          },
          {
            "name": "feeMinLamports",
            "type": "u64"
          },
          {
            "name": "byRole",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "diamondOpenArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "loanId",
            "type": "u64"
          },
          {
            "name": "amountIn",
            "type": "u64"
          },
          {
            "name": "principal",
            "type": "u64"
          },
          {
            "name": "termDays",
            "type": "u16"
          },
          {
            "name": "maxFee",
            "docs": [
              "the open fails if the upfront fee would be higher (a fee raise landing first)"
            ],
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondOpened",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "borrower",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "collateralTokens",
            "type": "u64"
          },
          {
            "name": "principal",
            "type": "u64"
          },
          {
            "name": "fee",
            "type": "u64"
          },
          {
            "name": "feeLenders",
            "type": "u64"
          },
          {
            "name": "feeInsurance",
            "type": "u64"
          },
          {
            "name": "feeTreasury",
            "type": "u64"
          },
          {
            "name": "termEnd",
            "type": "i64"
          },
          {
            "name": "pOrigQ64",
            "type": "u128"
          },
          {
            "name": "ltvBps",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondRecovered",
      "docs": [
        "A recovery sale of a surrendered lot: proceeds restore the junior loss of the surrender",
        "(same epoch) first, then go to insurance."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "tokensSold",
            "type": "u64"
          },
          {
            "name": "proceeds",
            "type": "u64"
          },
          {
            "name": "toJunior",
            "type": "u64"
          },
          {
            "name": "toInsurance",
            "type": "u64"
          },
          {
            "name": "floorQ64",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "diamondRepaid",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "payer",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "graceFee",
            "docs": [
              "grace fee paid first (owner decision 4), inside `lamports`"
            ],
            "type": "u64"
          },
          {
            "name": "debtRepaid",
            "type": "u64"
          },
          {
            "name": "penalty",
            "type": "u64"
          },
          {
            "name": "newDebt",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondSliceSold",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "tokensSold",
            "type": "u64"
          },
          {
            "name": "proceeds",
            "type": "u64"
          },
          {
            "name": "debtRepaid",
            "type": "u64"
          },
          {
            "name": "penalty",
            "type": "u64"
          },
          {
            "name": "keeperFee",
            "type": "u64"
          },
          {
            "name": "insuranceFee",
            "type": "u64"
          },
          {
            "name": "lenderFee",
            "type": "u64"
          },
          {
            "name": "surplusLamports",
            "type": "u64"
          },
          {
            "name": "tokensReturned",
            "type": "u64"
          },
          {
            "name": "pMidQ64",
            "type": "u128"
          },
          {
            "name": "brakeRefQ64",
            "type": "u128"
          },
          {
            "name": "graceFee",
            "docs": [
              "grace fee paid out of the borrower's surplus (R7-I2); `surplus_lamports` is after it"
            ],
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondStatus",
      "type": {
        "kind": "enum",
        "variants": [
          {
            "name": "active"
          },
          {
            "name": "defaulted"
          },
          {
            "name": "auction"
          },
          {
            "name": "repaid"
          },
          {
            "name": "badDebt"
          },
          {
            "name": "surrendered"
          }
        ]
      }
    },
    {
      "name": "diamondSurrendered",
      "docs": [
        "D4-H1/M1: the final round ended unsold; debt written off, the lot kept for recovery."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "debtWrittenOff",
            "type": "u64"
          },
          {
            "name": "tokens",
            "type": "u64"
          },
          {
            "name": "recoveryFloorQ64",
            "type": "u128"
          },
          {
            "name": "owedSenior",
            "type": "u64"
          },
          {
            "name": "owedJunior",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "diamondTightenArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "disable",
            "type": "bool"
          },
          {
            "name": "ltvBps",
            "type": {
              "option": "u16"
            }
          },
          {
            "name": "maxTermDays",
            "type": {
              "option": "u16"
            }
          },
          {
            "name": "feeBps7d",
            "type": {
              "option": "u16"
            }
          },
          {
            "name": "feeMinLamports",
            "type": {
              "option": "u64"
            }
          }
        ]
      }
    },
    {
      "name": "extended",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "newDebt",
            "type": "u64"
          },
          {
            "name": "newRateBps",
            "type": "u32"
          },
          {
            "name": "newTermEnd",
            "type": "i64"
          }
        ]
      }
    },
    {
      "name": "feeRouteChanged",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "ok",
            "type": "bool"
          },
          {
            "name": "lamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "flagged",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "kind",
            "docs": [
              "the loan's breach after this flag: 0 none (cleared, or never breached), 1 soft,",
              "2 hard, 3 expiry. A healthy spot that prior-slot prices do not confirm leaves the",
              "breach as it was (R7-M1), so this is the breach kept, not the spot reading"
            ],
            "type": "u8"
          },
          {
            "name": "ltvSpotBps",
            "type": "u64"
          },
          {
            "name": "ltvConfBps",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "freshBudgetMoved",
      "docs": [
        "FreshBudget movements (young-coin loans, owner decision 2026-12-14). kind: 0 = top-up,",
        "1 = treasury sweep, 2 = withdrawal to the treasury."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "kind",
            "type": "u8"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "budgetAfter",
            "type": "u64"
          },
          {
            "name": "youngDebt",
            "type": "u64"
          },
          {
            "name": "by",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "initArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "admin",
            "type": "pubkey"
          },
          {
            "name": "guardian",
            "type": "pubkey"
          },
          {
            "name": "riskAttestor",
            "type": "pubkey"
          },
          {
            "name": "relayer",
            "type": "pubkey"
          },
          {
            "name": "vouchMint",
            "type": "pubkey"
          },
          {
            "name": "maxLoan",
            "type": "u64"
          },
          {
            "name": "maxBook",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "initialized",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "admin",
            "type": "pubkey"
          },
          {
            "name": "deadSharesLamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "juniorUnstake",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "valueAtRequest",
            "type": "u64"
          },
          {
            "name": "requestedAt",
            "type": "i64"
          },
          {
            "name": "epoch",
            "type": "u32"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "juniorWithdrawRequested",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "valueAtRequest",
            "type": "u64"
          },
          {
            "name": "cancelled",
            "type": "bool"
          }
        ]
      }
    },
    {
      "name": "keeperRemoved",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "keeper",
            "type": "pubkey"
          },
          {
            "name": "by",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "lastObs",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "pQ64",
            "docs": [
              "raw, unclamped p_mid"
            ],
            "type": {
              "array": [
                "u8",
                16
              ]
            }
          }
        ]
      }
    },
    {
      "name": "layoutMigrated",
      "docs": [
        "`migrate_pool` / `migrate_market` grew an account written by an earlier layout.",
        "kind: 0 = Pool, 1 = Market."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "kind",
            "type": "u8"
          },
          {
            "name": "account",
            "type": "pubkey"
          },
          {
            "name": "oldLen",
            "type": "u32"
          },
          {
            "name": "newLen",
            "type": "u32"
          }
        ]
      }
    },
    {
      "name": "lenderPosition",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "tranche",
            "type": "u8"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "deposited",
            "type": "u64"
          },
          {
            "name": "withdrawn",
            "type": "u64"
          },
          {
            "name": "epoch",
            "docs": [
              "junior epoch the shares belong to (shares from a wiped epoch are void)"
            ],
            "type": "u32"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "limits",
      "docs": [
        "Admin-set size limits of new borrows (Limits PDA `[\"limits\"]`, created by the first",
        "`set_limits`). They used to be program constants; the constants are now the defaults that",
        "apply while the PDA does not exist (`Limits::DEFAULT`), so the upgrade itself changes no",
        "limit. Each field is bounded on chain (`Limits::validate`)."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "version",
            "type": "u8"
          },
          {
            "name": "tokenCapEquityBps",
            "docs": [
              "per-coin debt ≤ this share of pool capital (`Pool::total_assets`)"
            ],
            "type": "u16"
          },
          {
            "name": "perLoanCapBps",
            "docs": [
              "one loan (one wallet per coin: LoanLock) ≤ this share of the coin's cap"
            ],
            "type": "u16"
          },
          {
            "name": "growthWindowBps",
            "docs": [
              "new debt per coin per hour ≤ this share of the coin's cap"
            ],
            "type": "u16"
          },
          {
            "name": "capStartRBps",
            "docs": [
              "R-scaled coin cap: starts at this share of R_real at listing, doubles every",
              "CAP_DOUBLING_S, up to `cap_max_r_bps`"
            ],
            "type": "u16"
          },
          {
            "name": "capMaxRBps",
            "type": "u16"
          },
          {
            "name": "insuranceBookMinBps",
            "docs": [
              "insurance ≥ this share of the book it backs (all loans but young-coin loans)"
            ],
            "type": "u16"
          },
          {
            "name": "youngGateS",
            "docs": [
              "young-coin gate: a borrow on a coin younger than this since graduation must fit in the",
              "spendable FreshBudget (open_loan, extend_loan). 0 = off. ≤ YOUNG_COIN_AGE_S: which",
              "loans count as young (`Pool.young_debt`, FreshBudget-first write-offs) stays fixed by",
              "that constant, so changing the gate never re-classifies a loan."
            ],
            "type": "u32"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "reserved",
            "docs": [
              "zero; room for later fields without a realloc"
            ],
            "type": {
              "array": [
                "u8",
                64
              ]
            }
          }
        ]
      }
    },
    {
      "name": "limitsArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "tokenCapEquityBps",
            "type": "u16"
          },
          {
            "name": "perLoanCapBps",
            "type": "u16"
          },
          {
            "name": "growthWindowBps",
            "type": "u16"
          },
          {
            "name": "capStartRBps",
            "type": "u16"
          },
          {
            "name": "capMaxRBps",
            "type": "u16"
          },
          {
            "name": "insuranceBookMinBps",
            "type": "u16"
          },
          {
            "name": "youngGateS",
            "type": "u32"
          }
        ]
      }
    },
    {
      "name": "limitsSet",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "tokenCapEquityBps",
            "type": "u16"
          },
          {
            "name": "perLoanCapBps",
            "type": "u16"
          },
          {
            "name": "growthWindowBps",
            "type": "u16"
          },
          {
            "name": "capStartRBps",
            "type": "u16"
          },
          {
            "name": "capMaxRBps",
            "type": "u16"
          },
          {
            "name": "insuranceBookMinBps",
            "type": "u16"
          },
          {
            "name": "youngGateS",
            "type": "u32"
          }
        ]
      }
    },
    {
      "name": "liquidated",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "kind",
            "docs": [
              "1 soft-1, 2 soft-2, 3 hard, 4 expiry"
            ],
            "type": "u8"
          },
          {
            "name": "tokensSold",
            "type": "u64"
          },
          {
            "name": "proceeds",
            "type": "u64"
          },
          {
            "name": "debtRepaid",
            "type": "u64"
          },
          {
            "name": "penalty",
            "type": "u64"
          },
          {
            "name": "keeperFee",
            "type": "u64"
          },
          {
            "name": "insuranceFee",
            "type": "u64"
          },
          {
            "name": "lenderFee",
            "type": "u64"
          },
          {
            "name": "surplusLamports",
            "type": "u64"
          },
          {
            "name": "tokensReturned",
            "type": "u64"
          },
          {
            "name": "ltvBeforeBps",
            "type": "u64"
          },
          {
            "name": "ltvAfterBps",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "listArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "tier",
            "type": "u8"
          },
          {
            "name": "ltv0Bps",
            "type": "u16"
          },
          {
            "name": "warnBps",
            "type": "u16"
          },
          {
            "name": "ltBps",
            "type": "u16"
          },
          {
            "name": "ltFullBps",
            "type": "u16"
          },
          {
            "name": "maxTermDays",
            "type": "u16"
          },
          {
            "name": "baseDebtCap",
            "type": "u64"
          },
          {
            "name": "insiderBps",
            "type": "u16"
          },
          {
            "name": "graduatedAt",
            "docs": [
              "read off chain from the migrate tx; bounded by `now`. No age gate: it only decides",
              "whether the coin's loans count against the pool's young-coin debt cap."
            ],
            "type": "i64"
          },
          {
            "name": "refPriceQ64",
            "docs": [
              "screener reference price, q64.64 lamports per base unit (the min(spot, 24 h TWAP) the",
              "mcap screen used). The stable price starts at min(p_mid, this)."
            ],
            "type": "u128"
          },
          {
            "name": "refTs",
            "docs": [
              "when the reference price was measured (unix s): ≤ now and ≥ now − MAX_REF_AGE_S"
            ],
            "type": "i64"
          }
        ]
      }
    },
    {
      "name": "loan",
      "docs": [
        "One loan (SPEC §6.4). `principal` is re-anchored on every payment:",
        "P ← debt − payment, t0 ← now."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "borrower",
            "type": "pubkey"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "loanId",
            "type": "u64"
          },
          {
            "name": "tier",
            "type": "u8"
          },
          {
            "name": "collateral",
            "type": "u64"
          },
          {
            "name": "principal",
            "type": "u64"
          },
          {
            "name": "rateBps",
            "type": "u32"
          },
          {
            "name": "t0",
            "type": "i64"
          },
          {
            "name": "openedAt",
            "type": "i64"
          },
          {
            "name": "termEnd",
            "type": "i64"
          },
          {
            "name": "status",
            "type": {
              "defined": {
                "name": "loanStatus"
              }
            }
          },
          {
            "name": "breachSince",
            "type": "i64"
          },
          {
            "name": "breachSlot",
            "type": "u64"
          },
          {
            "name": "breachKind",
            "type": {
              "defined": {
                "name": "breachKind"
              }
            }
          },
          {
            "name": "liqRounds",
            "type": "u16"
          },
          {
            "name": "lastLiqSlot",
            "type": "u64"
          },
          {
            "name": "lastFillTs",
            "type": "i64"
          },
          {
            "name": "penaltyCollected",
            "docs": [
              "lender + insurance penalty portions collected over the loan's life (§6.10 step 1)"
            ],
            "type": "u64"
          },
          {
            "name": "penaltyBps",
            "docs": [
              "default penalty π, fixed at open (Config.penalty_bps then): config changes never",
              "reach a live loan (D4-L2, the M-5 rule)"
            ],
            "type": "u16"
          },
          {
            "name": "auction",
            "type": {
              "defined": {
                "name": "auctionState"
              }
            }
          },
          {
            "name": "protection",
            "type": {
              "defined": {
                "name": "protection"
              }
            }
          },
          {
            "name": "vault",
            "docs": [
              "ATA(loan, mint, mint_owner) holding the collateral"
            ],
            "type": "pubkey"
          },
          {
            "name": "rentPayer",
            "type": "pubkey"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "loanClosed",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "tokensReturned",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "loanLock",
      "docs": [
        "Marker enforcing one open loan per wallet per market (§3.2)."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "bump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "loanOpened",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "borrower",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "collateralTokens",
            "type": "u64"
          },
          {
            "name": "principal",
            "type": "u64"
          },
          {
            "name": "rateBps",
            "type": "u32"
          },
          {
            "name": "termEnd",
            "type": "i64"
          },
          {
            "name": "pOrigQ64",
            "type": "u128"
          },
          {
            "name": "ltvBps",
            "type": "u64"
          },
          {
            "name": "originationFee",
            "type": "u64"
          },
          {
            "name": "relayerReimb",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "loanStatus",
      "type": {
        "kind": "enum",
        "variants": [
          {
            "name": "active"
          },
          {
            "name": "grace"
          },
          {
            "name": "liquidating"
          },
          {
            "name": "auction"
          },
          {
            "name": "repaid"
          },
          {
            "name": "closed"
          },
          {
            "name": "badDebt"
          }
        ]
      }
    },
    {
      "name": "manipKSet",
      "docs": [
        "Manipulation cap k changed (docs/oracle-attack.md). Raising it above the",
        "no-arbitrage bound relies on arbitrage inside the confirmation window."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "oldKBps",
            "type": "u16"
          },
          {
            "name": "newKBps",
            "type": "u16"
          },
          {
            "name": "by",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "market",
      "docs": [
        "Per-mint market (SPEC §6.4). Caps are global per token (§5.5)."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "mintOwner",
            "type": "pubkey"
          },
          {
            "name": "decimals",
            "type": "u8"
          },
          {
            "name": "extFingerprint",
            "docs": [
              "bitmask of Token-2022 extension types present at listing"
            ],
            "type": "u64"
          },
          {
            "name": "ammPool",
            "type": "pubkey"
          },
          {
            "name": "baseVault",
            "type": "pubkey"
          },
          {
            "name": "quoteVault",
            "type": "pubkey"
          },
          {
            "name": "venue",
            "type": {
              "defined": {
                "name": "venue"
              }
            }
          },
          {
            "name": "seller",
            "type": "pubkey"
          },
          {
            "name": "sellerBaseAta",
            "type": "pubkey"
          },
          {
            "name": "sellerWsolAta",
            "type": "pubkey"
          },
          {
            "name": "sellerUva",
            "type": "pubkey"
          },
          {
            "name": "tier",
            "docs": [
              "always TIER_ID (0): one terms set for every coin (owner spec 2026-12-14)"
            ],
            "type": "u8"
          },
          {
            "name": "graduatedAt",
            "docs": [
              "graduation time from the migrate tx, recorded at listing (informational: no age gate)"
            ],
            "type": "i64"
          },
          {
            "name": "listedAt",
            "type": "i64"
          },
          {
            "name": "inGateSince",
            "docs": [
              "first observation of the current R ≥ 150 SOL run, 0 while the gate is not held"
            ],
            "type": "i64"
          },
          {
            "name": "ltv0Bps",
            "type": "u16"
          },
          {
            "name": "warnBps",
            "type": "u16"
          },
          {
            "name": "ltBps",
            "type": "u16"
          },
          {
            "name": "ltFullBps",
            "type": "u16"
          },
          {
            "name": "maxTermDays",
            "type": "u16"
          },
          {
            "name": "insiderBps",
            "docs": [
              "measured insider share X"
            ],
            "type": "u16"
          },
          {
            "name": "borrowHoldUntil",
            "type": "i64"
          },
          {
            "name": "baseDebtCap",
            "type": "u64"
          },
          {
            "name": "debtCap",
            "docs": [
              "last computed effective (boosted) cap"
            ],
            "type": "u64"
          },
          {
            "name": "totalDebt",
            "type": "u64"
          },
          {
            "name": "totalCollateral",
            "type": "u64"
          },
          {
            "name": "windowStartTs",
            "type": "i64"
          },
          {
            "name": "windowNewDebt",
            "type": "u64"
          },
          {
            "name": "perWalletCapBps",
            "type": "u16"
          },
          {
            "name": "feeRouted",
            "type": "bool"
          },
          {
            "name": "feeRouteBroken",
            "type": "bool"
          },
          {
            "name": "hasBacking",
            "type": "bool"
          },
          {
            "name": "holderReward",
            "type": "bool"
          },
          {
            "name": "status",
            "type": {
              "defined": {
                "name": "marketStatus"
              }
            }
          },
          {
            "name": "raiseWindowStart",
            "type": "i64"
          },
          {
            "name": "raiseWindowBase",
            "type": "u64"
          },
          {
            "name": "emptySince",
            "type": "i64"
          },
          {
            "name": "openLoans",
            "type": "u32"
          },
          {
            "name": "oracleBump",
            "type": "u8"
          },
          {
            "name": "sellerBump",
            "type": "u8"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "backingBump",
            "docs": [
              "canonical bumps of the coin's Backing and DiamondMarket PDAs, stored at listing so hot",
              "instructions (liquidate, sales, borrows) re-derive them with one hash instead of a bump",
              "search whose cost varies per coin"
            ],
            "type": "u8"
          },
          {
            "name": "diamondBump",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "marketListed",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "tier",
            "type": "u8"
          },
          {
            "name": "ltv0",
            "type": "u16"
          },
          {
            "name": "lt",
            "type": "u16"
          },
          {
            "name": "ltFull",
            "type": "u16"
          },
          {
            "name": "baseDebtCap",
            "type": "u64"
          },
          {
            "name": "insiderBps",
            "type": "u16"
          },
          {
            "name": "byRole",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "marketRaised",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "tier",
            "type": "u8"
          },
          {
            "name": "ltv0",
            "type": "u16"
          },
          {
            "name": "lt",
            "type": "u16"
          },
          {
            "name": "ltFull",
            "type": "u16"
          },
          {
            "name": "baseDebtCap",
            "type": "u64"
          },
          {
            "name": "insiderBps",
            "type": "u16"
          },
          {
            "name": "status",
            "type": "u8"
          },
          {
            "name": "byRole",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "marketReclaimed",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "marketStatus",
      "type": {
        "kind": "enum",
        "variants": [
          {
            "name": "active"
          },
          {
            "name": "reduceOnly"
          },
          {
            "name": "frozen"
          }
        ]
      }
    },
    {
      "name": "marketTightened",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "tier",
            "type": "u8"
          },
          {
            "name": "ltv0",
            "type": "u16"
          },
          {
            "name": "lt",
            "type": "u16"
          },
          {
            "name": "ltFull",
            "type": "u16"
          },
          {
            "name": "baseDebtCap",
            "type": "u64"
          },
          {
            "name": "insiderBps",
            "type": "u16"
          },
          {
            "name": "borrowHoldUntil",
            "type": "i64"
          },
          {
            "name": "status",
            "type": "u8"
          },
          {
            "name": "byRole",
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "observation",
      "docs": [
        "One spaced, clamped ring observation. Prices are q64.64 lamports per base",
        "unit stored as little-endian bytes so the zero-copy layout is identical on",
        "host and SBF."
      ],
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "pQ64",
            "docs": [
              "clamped price used for the cumulative"
            ],
            "type": {
              "array": [
                "u8",
                16
              ]
            }
          },
          {
            "name": "cumQ64",
            "docs": [
              "wrapping cumulative Σ p_obs·Δt"
            ],
            "type": {
              "array": [
                "u8",
                16
              ]
            }
          }
        ]
      }
    },
    {
      "name": "openArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "loanId",
            "type": "u64"
          },
          {
            "name": "amountIn",
            "type": "u64"
          },
          {
            "name": "principal",
            "type": "u64"
          },
          {
            "name": "termDays",
            "type": "u16"
          },
          {
            "name": "protection",
            "type": {
              "option": {
                "defined": {
                  "name": "protectionArgs"
                }
              }
            }
          }
        ]
      }
    },
    {
      "name": "oracle",
      "docs": [
        "Per-market price oracle (SPEC §4.2–§4.3).",
        "",
        "Two rings with different jobs (README \"Oracle\"):",
        "- `obs`: 60 s spaced, clamped ±10% against TWAP30. Slow and conservative; it",
        "prices anything that grows borrowing power (TWAP30, stable price) and anchors",
        "the dislocation budget and the auction floor.",
        "- `conf`: raw p_mid, at most one sample per slot, ≥ 2 s apart, each sample",
        "weighing ≤ 15 s. Unclamped TWAP_2m for liquidation/protection confirmations,",
        "so a sustained crash confirms in about 2 min, while a one-slot dump",
        "moves it by ≤ 1/8 of the dump.",
        "",
        "The fields after `max_dev_bps` were added in v2 (`migrate_oracle` grows v1 accounts)."
      ],
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "obs",
            "type": {
              "array": [
                {
                  "defined": {
                    "name": "observation"
                  }
                },
                64
              ]
            }
          },
          {
            "name": "last",
            "docs": [
              "written by every protocol read, no spacing"
            ],
            "type": {
              "defined": {
                "name": "lastObs"
              }
            }
          },
          {
            "name": "prior",
            "docs": [
              "the `last` value from the most recent earlier slot"
            ],
            "type": {
              "defined": {
                "name": "lastObs"
              }
            }
          },
          {
            "name": "pStableQ64",
            "type": {
              "array": [
                "u8",
                16
              ]
            }
          },
          {
            "name": "stableTs",
            "type": "i64"
          },
          {
            "name": "head",
            "type": "u16"
          },
          {
            "name": "count",
            "type": "u16"
          },
          {
            "name": "minSpacingS",
            "type": "u16"
          },
          {
            "name": "maxDevBps",
            "type": "u16"
          },
          {
            "name": "conf",
            "type": {
              "array": [
                {
                  "defined": {
                    "name": "lastObs"
                  }
                },
                64
              ]
            }
          },
          {
            "name": "confHead",
            "type": "u16"
          },
          {
            "name": "confCount",
            "type": "u16"
          },
          {
            "name": "manipKBps",
            "docs": [
              "manipulation cap k (bps): token debt ≤ k·f_a·R_real (docs/oracle-attack.md)"
            ],
            "type": "u16"
          },
          {
            "name": "pad",
            "type": "u16"
          },
          {
            "name": "budgetStartTs",
            "docs": [
              "dislocation budget window (TWAP-confirmed sales)"
            ],
            "type": "i64"
          },
          {
            "name": "budgetUsed",
            "docs": [
              "estimated attacker gain booked in the current window, lamports"
            ],
            "type": "u64"
          },
          {
            "name": "saleStartTs",
            "docs": [
              "sale-time manipulation cap window (every sale path, H-2)"
            ],
            "type": "i64"
          },
          {
            "name": "saleUsed",
            "docs": [
              "anchor value of collateral sold in the current window, lamports"
            ],
            "type": "u64"
          },
          {
            "name": "rLowSince",
            "docs": [
              "first observation of the current R < 150 SOL run (M-4), 0 when R is fine"
            ],
            "type": "i64"
          }
        ]
      }
    },
    {
      "name": "oracleMigrated",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "oldLen",
            "type": "u32"
          },
          {
            "name": "newLen",
            "type": "u32"
          }
        ]
      }
    },
    {
      "name": "paramsArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "lenderShareBps",
            "type": "u16"
          },
          {
            "name": "insuranceShareBps",
            "type": "u16"
          },
          {
            "name": "treasuryShareBps",
            "type": "u16"
          },
          {
            "name": "rate",
            "type": {
              "defined": {
                "name": "rateParams"
              }
            }
          },
          {
            "name": "utilCapBps",
            "type": "u16"
          },
          {
            "name": "juniorMinBps",
            "type": "u16"
          },
          {
            "name": "juniorWeightBps",
            "type": "u32"
          },
          {
            "name": "originationBps",
            "type": "u16"
          },
          {
            "name": "penaltyBps",
            "type": "u16"
          },
          {
            "name": "maxLoan",
            "type": "u64"
          },
          {
            "name": "maxBook",
            "type": "u64"
          },
          {
            "name": "outsideLpEnabled",
            "type": "bool"
          },
          {
            "name": "teamRegistryHash",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          }
        ]
      }
    },
    {
      "name": "paramsSet",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "lenderShareBps",
            "type": "u16"
          },
          {
            "name": "insuranceShareBps",
            "type": "u16"
          },
          {
            "name": "treasuryShareBps",
            "type": "u16"
          },
          {
            "name": "originationBps",
            "type": "u16"
          },
          {
            "name": "penaltyBps",
            "type": "u16"
          },
          {
            "name": "maxLoan",
            "type": "u64"
          },
          {
            "name": "maxBook",
            "type": "u64"
          },
          {
            "name": "outsideLpEnabled",
            "type": "bool"
          }
        ]
      }
    },
    {
      "name": "paused",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "scopes",
            "type": "u16"
          },
          {
            "name": "lpUntil",
            "type": "i64"
          },
          {
            "name": "liqUntil",
            "type": "i64"
          },
          {
            "name": "by",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "pool",
      "docs": [
        "The Main Pool (SPEC §5.1, §6.4). Interest accrues as `accA·Δt` (base rate);",
        "the lender share goes into tranche assets, the protocol share is realised",
        "only when interest is actually paid."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "tranches",
            "type": {
              "array": [
                {
                  "defined": {
                    "name": "tranche"
                  }
                },
                2
              ]
            }
          },
          {
            "name": "idleLamports",
            "docs": [
              "mirror of pool vault lamports minus rent"
            ],
            "type": "u64"
          },
          {
            "name": "totalPrincipal",
            "type": "u128"
          },
          {
            "name": "accA",
            "docs": [
              "Σ P_i·r_i (bps)"
            ],
            "type": "u128"
          },
          {
            "name": "accB",
            "docs": [
              "Σ P_i·r_i·t0_i"
            ],
            "type": "u128"
          },
          {
            "name": "lastAccrualTs",
            "type": "i64"
          },
          {
            "name": "accrualCarry",
            "type": "u128"
          },
          {
            "name": "lenderShareBps",
            "type": "u16"
          },
          {
            "name": "insuranceShareBps",
            "type": "u16"
          },
          {
            "name": "treasuryShareBps",
            "type": "u16"
          },
          {
            "name": "rate",
            "type": {
              "defined": {
                "name": "rateParams"
              }
            }
          },
          {
            "name": "utilCapBps",
            "type": "u16"
          },
          {
            "name": "juniorMinBps",
            "type": "u16"
          },
          {
            "name": "juniorWeightBps",
            "type": "u32"
          },
          {
            "name": "queue",
            "type": {
              "defined": {
                "name": "withdrawQueue"
              }
            }
          },
          {
            "name": "insuranceTargetLamports",
            "type": "u64"
          },
          {
            "name": "largestTokenCap",
            "type": "u64"
          },
          {
            "name": "badDebtTotal",
            "type": "u128"
          },
          {
            "name": "interestEarnedTotal",
            "type": "u128"
          },
          {
            "name": "juniorEpoch",
            "type": "u32"
          },
          {
            "name": "vaultBump",
            "type": "u8"
          },
          {
            "name": "insuranceBump",
            "type": "u8"
          },
          {
            "name": "treasuryBump",
            "type": "u8"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "youngDebt",
            "docs": [
              "Σ principal of Flex loans opened while their coin was < YOUNG_COIN_AGE_S since",
              "graduation; they stay counted until repaid or written off, even after the coin ages"
            ],
            "type": "u64"
          },
          {
            "name": "freshBump",
            "docs": [
              "FreshBudget PDA bump: the lamport account that backs young-coin loans (≥ young_debt at",
              "every young open) and takes their write-offs before the §6.10 waterfall"
            ],
            "type": "u8"
          },
          {
            "name": "freshSweepBps",
            "docs": [
              "share of spendable treasury a keeper or the admin may sweep into FreshBudget per day"
            ],
            "type": "u16"
          },
          {
            "name": "freshLastSweepTs",
            "type": "i64"
          }
        ]
      }
    },
    {
      "name": "priceObserved",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "pMidQ64",
            "type": "u128"
          },
          {
            "name": "twap30Q64",
            "type": "u128"
          },
          {
            "name": "pStableQ64",
            "type": "u128"
          },
          {
            "name": "rReal",
            "type": "u64"
          },
          {
            "name": "inGateSince",
            "type": "i64"
          },
          {
            "name": "appended",
            "type": "bool"
          }
        ]
      }
    },
    {
      "name": "priceRule",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "armed",
            "type": "bool"
          },
          {
            "name": "triggerQ64",
            "docs": [
              "p_mid threshold, q64.64 lamports per base unit"
            ],
            "type": "u128"
          },
          {
            "name": "sellBps",
            "type": "u16"
          },
          {
            "name": "persistS",
            "type": "u32"
          }
        ]
      }
    },
    {
      "name": "protection",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "adl",
            "type": {
              "defined": {
                "name": "adlRule"
              }
            }
          },
          {
            "name": "tp",
            "type": {
              "defined": {
                "name": "priceRule"
              }
            }
          },
          {
            "name": "sl",
            "type": {
              "defined": {
                "name": "priceRule"
              }
            }
          }
        ]
      }
    },
    {
      "name": "protectionArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "adl",
            "type": {
              "defined": {
                "name": "adlRule"
              }
            }
          },
          {
            "name": "tp",
            "type": {
              "defined": {
                "name": "priceRule"
              }
            }
          },
          {
            "name": "sl",
            "type": {
              "defined": {
                "name": "priceRule"
              }
            }
          }
        ]
      }
    },
    {
      "name": "protectionExecuted",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "kind",
            "docs": [
              "0 ADL, 1 TP, 2 SL, 3 repay_with_collateral"
            ],
            "type": "u8"
          },
          {
            "name": "tokensSold",
            "type": "u64"
          },
          {
            "name": "proceeds",
            "type": "u64"
          },
          {
            "name": "debtRepaid",
            "type": "u64"
          },
          {
            "name": "fee",
            "type": "u64"
          },
          {
            "name": "surplusLamports",
            "type": "u64"
          },
          {
            "name": "tokensReturned",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "protectionSet",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "adlArmed",
            "type": "bool"
          },
          {
            "name": "adlTriggerBps",
            "type": "u16"
          },
          {
            "name": "adlTargetBps",
            "type": "u16"
          },
          {
            "name": "tpArmed",
            "type": "bool"
          },
          {
            "name": "tpTriggerQ64",
            "type": "u128"
          },
          {
            "name": "slArmed",
            "type": "bool"
          },
          {
            "name": "slTriggerQ64",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "raiseArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "tier",
            "type": "u8"
          },
          {
            "name": "ltv0Bps",
            "type": "u16"
          },
          {
            "name": "warnBps",
            "type": "u16"
          },
          {
            "name": "ltBps",
            "type": "u16"
          },
          {
            "name": "ltFullBps",
            "type": "u16"
          },
          {
            "name": "maxTermDays",
            "type": "u16"
          },
          {
            "name": "baseDebtCap",
            "type": "u64"
          },
          {
            "name": "insiderBps",
            "type": "u16"
          },
          {
            "name": "status",
            "type": {
              "defined": {
                "name": "marketStatus"
              }
            }
          }
        ]
      }
    },
    {
      "name": "rateParams",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "uOptBps",
            "type": "u32"
          },
          {
            "name": "slope1Bps",
            "type": "u32"
          },
          {
            "name": "slope2Bps",
            "type": "u32"
          },
          {
            "name": "l1BaseBps",
            "type": "u32"
          },
          {
            "name": "l2BaseBps",
            "type": "u32"
          }
        ]
      }
    },
    {
      "name": "repaid",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "loan",
            "type": "pubkey"
          },
          {
            "name": "payer",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "interestPaid",
            "type": "u64"
          },
          {
            "name": "principalPaid",
            "type": "u64"
          },
          {
            "name": "newDebt",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "rolesArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "admin",
            "type": "pubkey"
          },
          {
            "name": "guardian",
            "type": "pubkey"
          },
          {
            "name": "riskAttestor",
            "type": "pubkey"
          },
          {
            "name": "relayer",
            "type": "pubkey"
          },
          {
            "name": "keepers",
            "type": {
              "array": [
                "pubkey",
                8
              ]
            }
          },
          {
            "name": "lpAllowlist",
            "type": {
              "array": [
                "pubkey",
                4
              ]
            }
          }
        ]
      }
    },
    {
      "name": "rolesSet",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "admin",
            "type": "pubkey"
          },
          {
            "name": "guardian",
            "type": "pubkey"
          },
          {
            "name": "riskAttestor",
            "type": "pubkey"
          },
          {
            "name": "relayer",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "tightenArgs",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "ltv0Bps",
            "type": {
              "option": "u16"
            }
          },
          {
            "name": "baseDebtCap",
            "type": {
              "option": "u64"
            }
          },
          {
            "name": "insiderBps",
            "type": {
              "option": "u16"
            }
          },
          {
            "name": "borrowHoldUntil",
            "type": {
              "option": "i64"
            }
          },
          {
            "name": "resetSeasoning",
            "type": "bool"
          },
          {
            "name": "status",
            "type": {
              "option": {
                "defined": {
                  "name": "marketStatus"
                }
              }
            }
          }
        ]
      }
    },
    {
      "name": "tranche",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "assets",
            "type": "u128"
          },
          {
            "name": "shares",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "treasuryCollected",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "to",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "venue",
      "type": {
        "kind": "enum",
        "variants": [
          {
            "name": "pumpSwap"
          },
          {
            "name": "curve"
          }
        ]
      }
    },
    {
      "name": "walletBlocked",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "market",
            "type": "pubkey"
          },
          {
            "name": "wallet",
            "type": "pubkey"
          },
          {
            "name": "reasonCode",
            "type": "u16"
          },
          {
            "name": "blocked",
            "type": "bool"
          }
        ]
      }
    },
    {
      "name": "windDown",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "scopes",
            "type": "u16"
          },
          {
            "name": "until",
            "type": "i64"
          }
        ]
      }
    },
    {
      "name": "windDownClaimed",
      "docs": [
        "Wind-down claim paid to the position owner; `unstake_shares` came from a",
        "folded JuniorUnstake."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "tranche",
            "type": "u8"
          },
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "unstakeShares",
            "type": "u128"
          },
          {
            "name": "sharePriceQ64",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "windDownDistributed",
      "docs": [
        "Wind-down distribution (§10.3): `source` 0 = insurance, 1 = Backing of `mint`, 2 = FreshBudget."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "source",
            "type": "u8"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "toSenior",
            "type": "u64"
          },
          {
            "name": "toJunior",
            "type": "u64"
          },
          {
            "name": "seniorPriceQ64",
            "type": "u128"
          },
          {
            "name": "juniorPriceQ64",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "withdrawPaid",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "tranche",
            "type": "u8"
          },
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "seq",
            "type": "u64"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "sharePriceQ64",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "withdrawQueue",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "headSeq",
            "docs": [
              "next request to pay"
            ],
            "type": "u64"
          },
          {
            "name": "tailSeq",
            "docs": [
              "next seq to assign"
            ],
            "type": "u64"
          },
          {
            "name": "queuedShares",
            "docs": [
              "senior shares locked in unpaid requests"
            ],
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "withdrawQueued",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "tranche",
            "type": "u8"
          },
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "seq",
            "type": "u64"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "sharePriceQ64",
            "type": "u128"
          }
        ]
      }
    },
    {
      "name": "withdrawn",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "ts",
            "type": "i64"
          },
          {
            "name": "tranche",
            "type": "u8"
          },
          {
            "name": "owner",
            "type": "pubkey"
          },
          {
            "name": "lamports",
            "type": "u64"
          },
          {
            "name": "shares",
            "type": "u128"
          },
          {
            "name": "sharePriceQ64",
            "type": "u128"
          }
        ]
      }
    }
  ]
};
